@echo off
setlocal
call C:\BuildTools\VC\Auxiliary\Build\vcvars64.bat >nul
if errorlevel 1 exit /b %errorlevel%
if not exist "%~dp0build" mkdir "%~dp0build"
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 /c "%~dp0capture.cpp" /Fo"%~dp0build\capture.obj"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 /c "%~dp0input.cpp" /Fo"%~dp0build\input.obj"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 /c "%~dp0encoder.cpp" /Fo"%~dp0build\encoder.obj"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 /DNM_DECODER_DEBUG /c "%~dp0decoder.cpp" /Fo"%~dp0build\decoder.obj"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 /c "%~dp0renderer.cpp" /Fo"%~dp0build\renderer.obj"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 /c "%~dp0viewer.cpp" /Fo"%~dp0build\viewer.obj"
if errorlevel 1 exit /b %errorlevel%
lib.exe /nologo /out:"%~dp0build\nm-capture.lib" "%~dp0build\capture.obj" "%~dp0build\input.obj" "%~dp0build\encoder.obj" "%~dp0build\decoder.obj" "%~dp0build\renderer.obj" "%~dp0build\viewer.obj"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 "%~dp0capture_probe.cpp" "%~dp0build\nm-capture.lib" d3d11.lib dxgi.lib user32.lib /Fo"%~dp0build\capture_probe.obj" /Fe"%~dp0build\capture_probe.exe"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 "%~dp0encoder_probe.cpp" mfplat.lib mfuuid.lib ole32.lib /Fo"%~dp0build\encoder_probe.obj" /Fe"%~dp0build\encoder_probe.exe"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 "%~dp0encode_probe.cpp" "%~dp0build\nm-capture.lib" d3d11.lib dxgi.lib mfplat.lib mfuuid.lib mf.lib ole32.lib oleaut32.lib user32.lib /Fo"%~dp0build\encode_probe.obj" /Fe"%~dp0build\encode_probe.exe"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 "%~dp0decode_probe.cpp" "%~dp0build\nm-capture.lib" mfplat.lib mfuuid.lib mf.lib ole32.lib oleaut32.lib /Fo"%~dp0build\decode_probe.obj" /Fe"%~dp0build\decode_probe.exe"
if errorlevel 1 exit /b %errorlevel%
cl.exe /nologo /std:c++17 /EHsc /W4 /WX /O2 "%~dp0synthetic_probe.cpp" "%~dp0build\nm-capture.lib" d3d11.lib dxgi.lib mfplat.lib mfuuid.lib mf.lib ole32.lib oleaut32.lib user32.lib /Fo"%~dp0build\synthetic_probe.obj" /Fe"%~dp0build\synthetic_probe.exe"
exit /b %errorlevel%
