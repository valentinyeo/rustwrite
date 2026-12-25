# Tray, Hotkey, Theme & Window

## Sub-features
- Single-instance mutex (`Local\AiRewriteGoSingleInstance`) and named event (`Local\AiRewriteGoShowWindow`)
- Hook-free `RegisterHotKey` (`Ctrl+Alt+Z`)
- Adaptive dark/light mode via Windows registry + DWM title bar + white/black PNG tray icons + registry theme watcher
- Subclassed multiline EDIT control (`Esc` hide, `Ctrl+Enter` Improve, `Ctrl+Shift+C` Copy & Hide, `Ctrl+Shift+V` Paste & Close, `Ctrl+Z` 10-step Undo)
- Win32 CRLF normalization (`normalize_crlf`)

## How to get to it (user POV)
Launch `zigwrite.exe` — icon sits in tray, `Ctrl+Alt+Z` pops open the editor preloaded from clipboard.

## Driving it with verify.py
`zigwrite --self-test` verifies `UndoStack` capacity/LIFO and `normalize_crlf` idempotence; Windows CI compiles and verifies the native Win32 release binary.

## Gotchas
- Win32 EDIT controls require `\r\n` line breaks; `normalize_crlf` guarantees no bare `\n` reaches the control.
