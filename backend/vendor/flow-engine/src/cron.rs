//! cron 表达式解析与匹配（2026-12-17，对照 Node-RED inject 用 cronosjs 的调度语义）。
//!
//! 无外部 cron crate 依赖（避免 vendor 生成工程拉新依赖失败），用 chrono 的本地时间：
//! - 支持标准 5 段 `分 时 日 月 周`，以及可选秒的 6 段 `秒 分 时 日 月 周`；
//! - 每段支持 `*`、`*/n`、`a-b`、`a,b`、`a-b/n`；
//! - 周用 0-7（0/7=周日），别名 sun..sat。
//! - `matches(expr, now)` 仅判断"当前时刻是否命中"——inject 以 1s 粒度轮询检查，
//!   命中且未在近 60s 触发过则注入（去重在 inject 执行器用 flow context 实现）。
//!
//! 识别性增强：比起 Node-RED 只支持 cronosjs 的写法，这里对非法表达式给出明确 Config 错误，
//! 且不 panic、不静默。

use chrono::{Datelike, Local, Timelike};
use crate::error::{FlowError, FlowResult};

#[derive(Debug, Clone)]
struct Field {
    values: Vec<u32>,
    /// 该段是否为通配 `*`（用于日/周的 Vixie 语义：两者都受限才是 OR，一个是 * 则以另一个为准）。
    wildcard: bool,
}

impl Field {
    fn matches(&self, v: u32) -> bool {
        self.values.contains(&v)
    }

    /// 解析单段，min..=max。`*/step`、`a-b`、`a,b`、`a-b/step`、单值。
    fn parse(s: &str, min: u32, max: u32) -> FlowResult<Self> {
        let s = s.trim();
        if s.is_empty() {
            return Err(FlowError::Config("cron 字段不能为空".into()));
        }
        let wildcard = s.split(',').all(|p| p.trim() == "*");
        let mut values = Vec::new();
        for part in s.split(',') {
            let part = part.trim();
            if part.is_empty() {
                return Err(FlowError::Config(format!("cron 段含空项：{s}")));
            }
            // 拆步长 `base/step`
            let (base, step) = if let Some((b, st)) = part.split_once('/') {
                let step = st.parse::<u32>().map_err(|_| {
                    FlowError::Config(format!("cron 步长非法：{part}"))
                })?;
                if step == 0 {
                    return Err(FlowError::Config("cron 步长不能为 0".into()));
                }
                (b.trim(), step)
            } else {
                (part, 1)
            };
            let (lo, hi) = if base == "*" {
                (min, max)
            } else if let Some((a, b)) = base.split_once('-') {
                let a = parse_num(a.trim(), min, max)?;
                let b = parse_num(b.trim(), min, max)?;
                if a > b {
                    return Err(FlowError::Config(format!("cron 区间反了：{base}")));
                }
                (a, b)
            } else {
                let v = parse_num(base, min, max)?;
                (v, v)
            };
            let mut v = lo;
            while v <= hi {
                values.push(v);
                v = v.saturating_add(step);
                if step == 1 && v == hi + 1 { break; }
            }
        }
        values.sort_unstable();
        values.dedup();
        if values.is_empty() {
            return Err(FlowError::Config(format!("cron 段无有效值：{s}")));
        }
        Ok(Self { values, wildcard })
    }
}

fn parse_num(s: &str, min: u32, max: u32) -> FlowResult<u32> {
    let v = s.parse::<u32>().map_err(|_| FlowError::Config(format!("cron 数值非法：{s}")))?;
    if !(min..=max).contains(&v) {
        return Err(FlowError::Config(format!("cron 数值 {v} 超出 {min}-{max}")));
    }
    Ok(v)
}

fn week_num(s: &str) -> FlowResult<u32> {
    let low = s.to_ascii_lowercase();
    let n = match low.as_str() {
        "sun" => 0, "mon" => 1, "tue" => 2, "wed" => 3,
        "thu" => 4, "fri" => 5, "sat" => 6,
        _ => return parse_num(&low, 0, 7),
    };
    Ok(n)
}

/// 解析后的 cron。6 段时首段为秒，5 段时秒固定为 0（分钟粒度）。
#[derive(Debug, Clone)]
pub struct CronExpr {
    /// 是否 6 段（含秒）。5 段时 sec 字段闲置，matches_now 忽略秒——避免 1 秒粒度
    /// poll 因漂移错过「第 0 秒」而整分钟不触发。
    has_sec: bool,
    sec: Field,
    min: Field,
    hour: Field,
    day: Field,
    month: Field,
    week: Field,
}

impl CronExpr {
    pub fn parse(expr: &str) -> FlowResult<Self> {
        let parts: Vec<&str> = expr.split_whitespace().collect();
        if parts.len() != 5 && parts.len() != 6 {
            return Err(FlowError::Config(format!(
                "cron 需要 5 或 6 段（分 时 日 月 周 / 秒 分 时 日 月 周），实际 {} 段：{expr}",
                parts.len()
            )));
        }
        let has_sec = parts.len() == 6;
        let (sec_s, rest) = if has_sec {
            (parts[0], &parts[1..])
        } else {
            ("0", parts.as_slice())
        };
        let month = Field::parse(rest[3], 1, 12)?;
        // 日期与星期：任一匹配即触发（Node-RED cronosjs / Vixie cron 口径）。
        let day = Field::parse(rest[2], 1, 31)?;
        let week = Field::parse_week(rest[4])?;
        Ok(Self {
            has_sec,
            sec: Field::parse(sec_s, 0, 59)?,
            min: Field::parse(rest[0], 0, 59)?,
            hour: Field::parse(rest[1], 0, 23)?,
            day,
            month,
            week,
        })
    }

    /// 当前本地时间是否命中。
    pub fn matches_now(&self) -> bool {
        self.matches_at(Local::now())
    }

    /// 是否 6 段（含秒）。
    pub fn has_seconds(&self) -> bool {
        self.has_sec
    }

    /// 指定时刻是否命中。
    pub fn matches_at(&self, now: chrono::DateTime<Local>) -> bool {
        let weekday = match now.weekday() {
            chrono::Weekday::Sun => 0,
            chrono::Weekday::Mon => 1,
            chrono::Weekday::Tue => 2,
            chrono::Weekday::Wed => 3,
            chrono::Weekday::Thu => 4,
            chrono::Weekday::Fri => 5,
            chrono::Weekday::Sat => 6,
        };
        (!self.has_sec || self.sec.matches(now.second()))
            && self.min.matches(now.minute())
            && self.hour.matches(now.hour())
            && self.month.matches(now.month())
            && day_week_match(&self.day, &self.week, now.day(), weekday)
    }

    /// 轮询去重：返回本次应触发的「时间片」序号（5 段 = 分钟序号，6 段 = 秒序号），None = 不触发。
    ///
    /// `since_slot` = 上次已触发的时间片（None = 首次）。
    /// - 5 段 cron 忽略秒（整分钟粒度）：当前分钟命中且还没在本分钟触发过 → 返回分钟序号；
    /// - 6 段 cron 逐秒判定：在 (since_slot, now] 里找命中秒（最多回看 5 秒，防 1s 轮询抖动漏秒）。
    ///   之前按分钟去重会把 `*/5 * * * * *` 压成每分钟一次（Node-RED cronosjs 是每 5 秒一次）。
    pub fn last_hit_slot(&self, since_slot: Option<i64>) -> Option<i64> {
        self.last_hit_slot_at(Local::now().timestamp(), since_slot)
    }

    /// 同上，但以给定 unix 秒为「当前时刻」（单测用，避免依赖真实时钟）。
    pub fn last_hit_slot_at(&self, now_sec: i64, since_slot: Option<i64>) -> Option<i64> {
        if !self.has_sec {
            let slot = now_sec.div_euclid(60);
            // 时间片比当前还大 = 换了表达式（单位不同）留下的旧值：视为首次
            let since = since_slot.filter(|s| *s <= slot);
            if since.is_some_and(|s| s >= slot) {
                return None;
            }
            let now = chrono::TimeZone::timestamp_opt(&Local, now_sec, 0).single()?;
            return self.matches_at(now).then_some(slot);
        }
        let since = since_slot.filter(|s| *s <= now_sec);
        let from = since
            .map(|s| s + 1)
            .unwrap_or(now_sec)
            .max(now_sec - 5);
        for sec in from..=now_sec {
            if let Some(t) = chrono::TimeZone::timestamp_opt(&Local, sec, 0).single() {
                if self.matches_at(t) {
                    return Some(sec);
                }
            }
        }
        None
    }
}

/// Vixie cron / cronosjs 的日-周判定：
/// - 两者都是 `*`  → 恒真；
/// - 只有日受限   → 看日；
/// - 只有周受限   → 看周；
/// - 两者都受限   → 任一匹配即触发（OR，Node-RED 与 Vixie 一致）。
/// 关键：不能简单 OR——日=`*` 时其值集合含全部 1..31，会让周约束被短路（每天误触发）。
fn day_week_match(day: &Field, week: &Field, dom: u32, dow: u32) -> bool {
    match (day.wildcard, week.wildcard) {
        (true, true) => true,
        (false, true) => day.matches(dom),
        (true, false) => week.matches(dow) || week.matches(dow + 7),
        (false, false) => day.matches(dom) || week.matches(dow) || week.matches(dow + 7),
    }
}

impl Field {
    /// 周字段：支持别名，`7` 归一成 `0`（周日），0..=7 都收。
    fn parse_week(s: &str) -> FlowResult<Self> {
        // 把每段里的 `sun..sat` 别名换成数字再走通用解析
        let normalized = s
            .split(',')
            .map(|part| {
                let (base, step) = match part.split_once('/') {
                    Some((b, st)) => (b, Some(st)),
                    None => (part, None),
                };
                let mapped = if let Some((a, b)) = base.split_once('-') {
                    format!("{}-{}", week_num(a)?, week_num(b)?)
                } else if base.trim() == "*" {
                    "*".to_string()
                } else {
                    week_num(base)?.to_string()
                };
                Ok(match step {
                    Some(st) => format!("{mapped}/{st}"),
                    None => mapped,
                })
            })
            .collect::<FlowResult<Vec<_>>>()?
            .join(",");
        let mut f = Field::parse(&normalized, 0, 7)?;
        let week_wild = s.trim() == "*";
        if f.values.contains(&7) && !f.values.contains(&0) {
            f.values.push(0);
        }
        f.values.retain(|v| *v <= 7);
        f.values.sort_unstable();
        f.values.dedup();
        f.wildcard = week_wild;
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_standard_five_fields() {
        let c = CronExpr::parse("*/5 * * * *").unwrap();
        assert!(c.min.matches(0));
        assert!(c.min.matches(25));
        assert!(!c.min.matches(7));
    }

    #[test]
    fn parse_six_fields_with_seconds() {
        let c = CronExpr::parse("30 0 12 * * *").unwrap();
        assert!(c.sec.matches(30));
        assert!(c.hour.matches(12));
    }

    #[test]
    fn parse_list_range_and_aliases() {
        let c = CronExpr::parse("0 9-17 * * mon-fri").unwrap();
        assert!(c.hour.matches(9));
        assert!(c.hour.matches(17));
        assert!(!c.hour.matches(18));
        assert!(c.week.matches(1));
        assert!(c.week.matches(5));
        assert!(!c.week.matches(0));
        let c2 = CronExpr::parse("0 0 * * sun").unwrap();
        assert!(c2.week.matches(0) || c2.week.matches(7));
    }

    #[test]
    fn invalid_expressions_are_errors() {
        assert!(CronExpr::parse("* * *").is_err());
        assert!(CronExpr::parse("60 * * * *").is_err());
        assert!(CronExpr::parse("*/0 * * * *").is_err());
        assert!(CronExpr::parse("5-3 * * * *").is_err());
        assert!(CronExpr::parse("abc * * * *").is_err());
    }

    #[test]
    fn day_week_uses_vixie_semantics() {
        let day_any = Field::parse("*", 1, 31).unwrap();
        let day_1 = Field::parse("1", 1, 31).unwrap();
        let week_any = Field::parse("*", 0, 7).unwrap();
        let weekdays = Field::parse("1-5", 0, 7).unwrap();
        // 只有周受限（日=*）：工作日 9:05 只在周一命中，周末不命中——
        // 这正是 UI 编译出的 "5 9 * * 1,2,3,4,5" 语义，简单 OR 会在这里错。
        assert!(day_week_match(&day_any, &weekdays, 12, 1));
        assert!(!day_week_match(&day_any, &weekdays, 12, 6));
        // 只有日受限
        assert!(day_week_match(&day_1, &week_any, 1, 6));
        assert!(!day_week_match(&day_1, &week_any, 2, 6));
        // 两者都受限：OR
        assert!(day_week_match(&day_1, &weekdays, 1, 6));
        assert!(day_week_match(&day_1, &weekdays, 2, 1));
        assert!(!day_week_match(&day_1, &weekdays, 2, 6));
        // 都通配
        assert!(day_week_match(&day_any, &week_any, 15, 3));
    }

    #[test]
    fn parses_scheduler_ui_compiled_crontabs() {
        // 对齐 TS flowSchedule.compileSchedule 的四种产物（2026-12-17）——
        // 面板四模式定时器编译出的 crontab 必须都能被引擎解析，否则「配了不生效」。
        // time：指定时刻 + 工作日
        CronExpr::parse("5 9 * * 1,2,3,4,5").unwrap();
        // interval-time：每 15 分钟、8-17 点、工作日
        let interval = CronExpr::parse("*/15 8-17 * * 1,2,3,4,5").unwrap();
        assert!(interval.min.matches(0));
        assert!(interval.min.matches(15));
        assert!(interval.hour.matches(8));
        assert!(interval.hour.matches(17));
        assert!(!interval.hour.matches(18));
        // 跨夜时段：22-23,0-1 点（复合区间带逗号）
        let overnight = CronExpr::parse("*/5 22-23,0-1 * * *").unwrap();
        assert!(overnight.hour.matches(22));
        assert!(overnight.hour.matches(23));
        assert!(overnight.hour.matches(0));
        assert!(overnight.hour.matches(1));
        assert!(!overnight.hour.matches(2));
        // 全选星期的 time
        CronExpr::parse("0 9 * * *").unwrap();
    }

    #[test]
    fn matches_now_uses_local_clock() {
        // 每分钟都匹配的表达式，任意时刻都该命中（秒=0 时；用 6 段全 * 保证秒也匹配）
        let c = CronExpr::parse("* * * * * *").unwrap();
        assert!(c.matches_now());
        // 不可能命中的月份
        let never = CronExpr::parse("0 0 1 2 3-4 *").unwrap();
        // 不强制断言 false（当前恰好 2 月 1 日且周一 3-4 会命中），只保证不 panic
        let _ = never.matches_now();
    }

    // ── 轮询去重时间片（2026-12-31）：6 段（含秒）必须按秒触发，不能被压成每分钟一次 ──
    // 1700000000 = 本地 2023-11-15 06:13:20（秒=20，%5==0；分=13，%5!=0）——用固定时刻避免依赖真实时钟。
    const T0: i64 = 1_700_000_000;

    #[test]
    fn six_field_cron_fires_every_matched_second() {
        let c = CronExpr::parse("*/5 * * * * *").unwrap();
        assert!(c.has_seconds());
        // 首次命中（T0 秒=20，命中 */5）
        assert_eq!(c.last_hit_slot_at(T0, None), Some(T0));
        // 同一秒内再轮询：不重复触发
        assert_eq!(c.last_hit_slot_at(T0, Some(T0)), None);
        // 1s 后（秒=21）：不命中
        assert_eq!(c.last_hit_slot_at(T0 + 1, Some(T0)), None);
        // 到秒=25：命中（从上次 20 起只回看 5 秒内）
        assert_eq!(c.last_hit_slot_at(T0 + 5, Some(T0)), Some(T0 + 5));
        // 轮询抖动漏了 1 秒（上次触发在秒 20，秒 26 才轮询）：回看窗口内仍能补到秒 25 那一次
        assert_eq!(c.last_hit_slot_at(T0 + 6, Some(T0)), Some(T0 + 5));
        // 下一次：上次 25，秒 31 轮询 → 补到秒 30
        assert_eq!(c.last_hit_slot_at(T0 + 11, Some(T0 + 5)), Some(T0 + 10));
        // 未命中秒：首次轮询落在秒=21，不触发
        assert_eq!(c.last_hit_slot_at(T0 + 1, None), None);
    }

    #[test]
    fn five_field_cron_still_dedupes_per_minute() {
        let c = CronExpr::parse("* * * * *").unwrap();
        assert!(!c.has_seconds());
        let minute_slot = T0.div_euclid(60);
        assert_eq!(c.last_hit_slot_at(T0, None), Some(minute_slot));
        // 同一分钟内再轮询：不重复
        assert_eq!(c.last_hit_slot_at(T0 + 30, Some(minute_slot)), None);
        // 下一分钟：触发
        assert_eq!(c.last_hit_slot_at(T0 + 60, Some(minute_slot)), Some(minute_slot + 1));
        // 换了表达式留下的「秒级」旧时间片（比当前分钟片大）：视为首次，不卡死
        assert_eq!(c.last_hit_slot_at(T0, Some(T0)), Some(minute_slot));
        // 分钟不匹配的表达式不触发
        let every5 = CronExpr::parse("*/5 * * * *").unwrap();
        assert_eq!(every5.last_hit_slot_at(T0, None), None); // 分=13 不命中 */5
    }
}
