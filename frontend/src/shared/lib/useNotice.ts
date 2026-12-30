/**
 * runtime/console/hooks/useNotice.ts — 画布顶部提示条（单一提示位，自动消失）。
 * 成功类操作调 clear() 立即收起旧提示；失败提示带默认时长（调用方可覆盖）。
 */
import { useCallback, useEffect, useRef, useState } from "react";

export function useNotice() {
  const [notice, setNotice] = useState<string | null>(null);
  const timer = useRef<number | null>(null);

  const clearNotice = useCallback(() => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
    setNotice(null);
  }, []);

  const showNotice = useCallback((message: string, ms = 4000) => {
    setNotice(message);
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      setNotice(null);
      timer.current = null;
    }, ms);
  }, []);

  useEffect(() => () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
  }, []);

  return { notice, showNotice, clearNotice };
}
