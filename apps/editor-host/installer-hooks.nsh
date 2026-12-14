!define ENGINE_DASHBOARD_EXE "game-engine-admin-dashboard.exe"
!define ENGINE_DASHBOARD_SHORTCUT "Admin Dashboard.lnk"
!define ENGINE_LAUNCHER_EXE "game-engine-launcher.exe"
!define ENGINE_LAUNCHER_SHORTCUT "Launcher.lnk"

Var InstallEngineDashboard

!macro NSIS_HOOK_PREINSTALL
  !insertmacro CheckIfAppIsRunning "${ENGINE_LAUNCHER_EXE}" "Game Engine Launcher"
  StrCpy $InstallEngineDashboard 0
  ${If} ${FileExists} "$INSTDIR\${ENGINE_DASHBOARD_EXE}"
    StrCpy $InstallEngineDashboard 1
  ${ElseIf} $PassiveMode <> 1
  ${AndIf} $UpdateMode <> 1
    ${IfNot} ${Silent}
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Install the optional Admin Dashboard for logs, metrics and the task board?" IDNO +2
      StrCpy $InstallEngineDashboard 1
    ${EndIf}
  ${EndIf}

  ${If} $InstallEngineDashboard = 1
    !insertmacro CheckIfAppIsRunning "${ENGINE_DASHBOARD_EXE}" "Game Engine Admin Dashboard"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $NoShortcutMode <> 1
    CreateShortCut "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_LAUNCHER_SHORTCUT}" "$INSTDIR\${ENGINE_LAUNCHER_EXE}"
  ${EndIf}
  ${If} $InstallEngineDashboard = 1
    SetOutPath "$INSTDIR"
    ClearErrors
    File "/oname=${ENGINE_DASHBOARD_EXE}" "$%GAME_ENGINE_ADMIN_BUNDLE_EXE%"
    ${If} ${Errors}
      Abort "Could not install the Admin Dashboard."
    ${EndIf}
    ${If} $NoShortcutMode <> 1
      CreateShortCut "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_DASHBOARD_SHORTCUT}" "$INSTDIR\${ENGINE_DASHBOARD_EXE}"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CheckIfAppIsRunning "${ENGINE_LAUNCHER_EXE}" "Game Engine Launcher"
  ${If} ${FileExists} "$INSTDIR\${ENGINE_DASHBOARD_EXE}"
    !insertmacro CheckIfAppIsRunning "${ENGINE_DASHBOARD_EXE}" "Game Engine Admin Dashboard"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_LAUNCHER_SHORTCUT}" "$INSTDIR\${ENGINE_LAUNCHER_EXE}"
  Pop $0
  ${If} $0 = 1
    !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_LAUNCHER_SHORTCUT}"
    Delete "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_LAUNCHER_SHORTCUT}"
  ${EndIf}
  !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_DASHBOARD_SHORTCUT}" "$INSTDIR\${ENGINE_DASHBOARD_EXE}"
  Pop $0
  ${If} $0 = 1
    !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_DASHBOARD_SHORTCUT}"
    Delete "$SMPROGRAMS\${PRODUCTNAME} ${ENGINE_DASHBOARD_SHORTCUT}"
  ${EndIf}
  Delete "$INSTDIR\${ENGINE_DASHBOARD_EXE}"
  RMDir "$INSTDIR"
!macroend
