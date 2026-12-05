!macro NSIS_HOOK_PREINSTALL
  ; 旧 win-dev のアンインストーラが残っていれば、静かに消す。
  ${If} ${FileExists} "$LOCALAPPDATA\win-dev\uninstall.exe"
    ExecWait '"$LOCALAPPDATA\win-dev\uninstall.exe" /S'
    RMDir /r "$LOCALAPPDATA\win-dev"
  ${EndIf}
!macroend
