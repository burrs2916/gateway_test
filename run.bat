@echo off
REM 独立网关运行脚本（Windows）：前台启动单进程网关（后端+前端+大屏）。
REM 外部可经服务管理器/nssm 管理本进程；GATEWAY_BIND 可覆盖监听地址。
cd /d "%~dp0"
set BIN=gateway-test.exe
if not exist "%BIN%" (echo [gateway] 未找到二进制 %BIN%，请确认包完整 & exit /b 1)
if "%GATEWAY_BIND%"=="" set GATEWAY_BIND=0.0.0.0:8084
echo [gateway] 启动 %BIN%，监听 %GATEWAY_BIND% - 浏览器访问 http://<IP>:8084/
"%BIN%" %*
