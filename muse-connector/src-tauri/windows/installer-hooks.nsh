; MuseLink NSIS installer hooks
; 等待安装目录内随包托管的 Everything.exe 与桌面协助驱动释放文件写锁，避免原地升级或卸载时覆盖失败。
; 只探测 $INSTDIR 内随包文件，绝不终止用户自行安装的系统实例。

!define MUSELINK_LOCK_WAIT_MAX_MS 6000
!define MUSELINK_LOCK_WAIT_STEP_MS 250

!macro MuseLinkWaitFileUnlocked _path _uid
  Push $R8
  Push $R9
  Push $0
  IfFileExists "${_path}" 0 muselink_lock_done_${_uid}
  StrCpy $R9 ${MUSELINK_LOCK_WAIT_MAX_MS}
  muselink_lock_loop_${_uid}:
    ClearErrors
    FileOpen $0 "${_path}" a
    ${IfNot} ${Errors}
      FileClose $0
      Goto muselink_lock_done_${_uid}
    ${EndIf}
    Sleep ${MUSELINK_LOCK_WAIT_STEP_MS}
    IntOp $R9 $R9 - ${MUSELINK_LOCK_WAIT_STEP_MS}
    ${If} $R9 > 0
      Goto muselink_lock_loop_${_uid}
    ${EndIf}
  muselink_lock_done_${_uid}:
  Pop $0
  Pop $R9
  Pop $R8
!macroend

!macro MuseLinkWaitBundledFilesUnlocked _uid
  !insertmacro MuseLinkWaitFileUnlocked "$INSTDIR\everything\Everything.exe" "${_uid}_ev"
  !insertmacro MuseLinkWaitFileUnlocked "$INSTDIR\desktop-engines\agent-desktop-win32-x64.exe" "${_uid}_ad"
  !insertmacro MuseLinkWaitFileUnlocked "$INSTDIR\desktop-engines\cua-driver.exe" "${_uid}_cua"
  !insertmacro MuseLinkWaitFileUnlocked "$INSTDIR\desktop-engines\cua-driver-uia.exe" "${_uid}_cuauia"
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro MuseLinkWaitBundledFilesUnlocked install
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro MuseLinkWaitBundledFilesUnlocked uninstall
!macroend
