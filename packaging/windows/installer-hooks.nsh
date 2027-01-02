; Skykeep's six apps in the Start menu beside Skykeep itself, as Linux has them in its launcher
; (packaging/apps): "Skykeep Notes" runs `skykeep --app notes`, and so on — named with Skykeep
; so typing "Notes" finds it and no other program's "Notes.lnk" is ever written over.
;
; Each shortcut carries its app's AppUserModelID, `<identifier>.Notes`, the one that app's
; window says once open (src-tauri/src/taskbar.rs): Windows gives each app its own taskbar
; button, and pins it as this shortcut. The "Skykeep" shortcut is Tauri's own, stamped with the
; identifier.
;
; Included by Tauri's installer.nsi (tauri.conf.json, bundle > windows > nsis > installerHooks);
; the MSI makes the same six from app-shortcuts.wxs. Every macro here is expanded inside that
; script, so its defines (PRODUCTNAME, BUNDLEID, MAINBINARYNAME), variables and COM helpers
; are there to use.

; A shortcut's AppUserModelID: Tauri's SetLnkAppUserModelId, for an ID other than BUNDLEID.
!macro SKYKEEP_LNK_APP_ID shortcut id
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${shortcut}", ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${id}") i.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_BSTR},,&i4 $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'
        System::Call 'Oleaut32::SysFreeString($3)'
        System::Free $4
        System::Free $5
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("${shortcut}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; The folder Tauri puts "Skykeep" in, into $R9: the Start menu itself, unless a folder is
; configured. Decided where the macro is used: this file is included before STARTMENUFOLDER is
; defined.
!macro SKYKEEP_MENU
  !if "${STARTMENUFOLDER}" != ""
    StrCpy $R9 "$SMPROGRAMS\$AppStartMenuFolder"
  !else
    StrCpy $R9 "$SMPROGRAMS"
  !endif
!macroend

; One app's shortcut, in $R9: "Skykeep Notes", `skykeep --app notes`, its own icon (installed in
; icons\ beside the program: packaging/windows/bundle-windows.json), its own ID.
!macro SKYKEEP_APP_SHORTCUT name arg comment
  CreateShortcut "$R9\${PRODUCTNAME} ${name}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "--app ${arg}" "$INSTDIR\icons\${arg}.ico" 0 SW_SHOWNORMAL "" "${comment}"
  !insertmacro SKYKEEP_LNK_APP_ID "$R9\${PRODUCTNAME} ${name}.lnk" "${BUNDLEID}.${name}"
!macroend

; One app's shortcut made again, only if it is there (an update): never one the person removed.
!macro SKYKEEP_APP_SHORTCUT_AGAIN name arg comment
  ${If} ${FileExists} "$R9\${PRODUCTNAME} ${name}.lnk"
    !insertmacro SKYKEEP_APP_SHORTCUT "${name}" "${arg}" "${comment}"
  ${EndIf}
!macroend

; One app's shortcut gone — unpinned first, and only if it is Skykeep's — with its jump list.
!macro SKYKEEP_APP_SHORTCUT_GONE name
  !insertmacro IsShortcutTarget "$R9\${PRODUCTNAME} ${name}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro UnpinShortcut "$R9\${PRODUCTNAME} ${name}.lnk"
    Delete "$R9\${PRODUCTNAME} ${name}.lnk"
  ${EndIf}
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_DestinationList} ${IID_ICustomDestinationList} r1 ""
  ${If} $1 P<> 0
    ${ICustomDestinationList::DeleteList} $1 '("${BUNDLEID}.${name}")'
    ${IUnknown::Release} $1 ""
  ${EndIf}
!macroend

; ---- Who holds skykeep.exe open, before Tauri's own check (CheckIfAppIsRunning, just after
; NSIS_HOOK_PREINSTALL). Since CLI 2.12 that check asks Windows' Restart Manager who has the
; program open and closes everyone it names: a virus scanner or Explorer reading the file for a
; moment is closed too, and one that can't be closed (a service) ends the setup, with nothing
; installed and Skykeep, which left for the update, not running (tauri#16809). So here first:
; wait for them, close Skykeep alone, and move the program aside from whoever still reads it, so
; the check finds nobody else. To go once tauri#16901 (it closes the app's own processes only) is
; in the CLI we use; starting Skykeep again after a failed update stays ours.

; The program, and its command line when a failed update is to start it again. Written by
; SKYKEEP_LET_GO, read by .onInstFailed: a function here is compiled before Tauri's script
; defines MAINBINARYNAME and its variables, so it can use none of them.
Var SkykeepProgram
Var SkykeepAgain

; Who has the program open: $R1 Skykeep's own processes, $R2 anyone else's. With `close` 1,
; Skykeep's own are closed (asked to, then ended), and nobody else is.
; Changes $0 to $8, $R3, $R4 and $R5.
!macro SKYKEEP_HOLDERS close
  StrCpy $R1 0
  StrCpy $R2 0
  !insertmacro RestartManager_StartSession $R3
  ${If} $R3 != ""
    !insertmacro RestartManager_RegisterFile $R3 "$SkykeepProgram"
    ${If} $0 = 0
      System::Call 'RSTRTMGR::RmGetList(i $R3, *i .r1, *i 0, p 0, *i .r2) i .r0'
      ${If} $0 = ${ERROR_MORE_DATA}
        ; Their RM_PROCESS_INFOs, 668 bytes each: the process ID and start time (12), its name
        ; (512), a service's name (128), four numbers (16). Room for a few that came since.
        IntOp $8 $1 + 8
        IntOp $0 $8 * 668
        System::Alloc $0
        Pop $R4
        System::Call 'RSTRTMGR::RmGetList(i $R3, *i .r1, *i r8r8, p $R4, *i .r2) i .r0'
        ${If} $0 <> 0
          ; Somebody, and no telling who: never closed.
          StrCpy $R2 1
          StrCpy $8 0
        ${EndIf}
        !if ${close} = 1
          !insertmacro RestartManager_StartSession $R5
        !endif
        StrCpy $4 $R4
        ${DoWhile} $8 > 0
          System::Call '*$4(i .r5)'
          StrCpy $7 ""
          System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r5) p .r6' ; its name only (QUERY_LIMITED_INFORMATION)
          ${If} $6 P<> 0
            System::Call 'kernel32::QueryFullProcessImageNameW(p r6, i 0, w .r7, *i ${NSIS_MAX_STRLEN}) i .r0'
            System::Call 'kernel32::CloseHandle(p r6)'
            ${IfThen} $0 = 0 ${|} StrCpy $7 "" ${|}
          ${EndIf}
          ${GetFileName} "$7" $7
          ; By its file's name, not its path: that can be written in more than one way, and
          ; whoever runs as skykeep.exe and has this program open is Skykeep.
          ${If} $7 == "${MAINBINARYNAME}.exe"
            IntOp $R1 $R1 + 1
            !if ${close} = 1
              System::Call 'RSTRTMGR::RmRegisterResources(i $R5, i 0, p 0, i 1, p r4, i 0, p 0)'
            !endif
          ${Else}
            IntOp $R2 $R2 + 1
          ${EndIf}
          IntPtrOp $4 $4 + 668
          IntOp $8 $8 - 1
        ${Loop}
        !if ${close} = 1
          ${If} $R5 != ""
            ${If} $R1 > 0
              System::Call 'RSTRTMGR::RmShutdown(i $R5, i ${RmForceShutdown}, p 0)'
            ${EndIf}
            !insertmacro RestartManager_EndSession $R5
          ${EndIf}
        !endif
        System::Free $R4
      ${EndIf}
    ${EndIf}
    !insertmacro RestartManager_EndSession $R3
  ${EndIf}
!macroend

; Wait until nobody has the program open, a quarter of a second at a time: up to 10 s for
; others (a scanner lets go within a few), 2 s for Skykeep itself, which is leaving for the
; update; what of it stays (`skykeep mcp`, kept open by another program) Tauri's check closes.
; Opened by hand with Skykeep running, that check asks at once, as it always did.
; Changes $R0 and what SKYKEEP_HOLDERS changes.
!macro SKYKEEP_WAIT
  StrCpy $R0 0
  ${Do}
    !insertmacro SKYKEEP_HOLDERS 0
    ${If} $R2 = 0
      ${If} $R1 = 0
      ${OrIf} $UpdateMode <> 1
      ${OrIf} $R0 >= 8
        ${Break}
      ${EndIf}
    ${EndIf}
    ${IfThen} $R0 >= 40 ${|} ${Break} ${|}
    Sleep 250
    IntOp $R0 $R0 + 1
  ${Loop}
!macroend

; The setup given up, whoever has the program open left alone. An update's window would stay
; open over it until closed by hand: it goes, and Skykeep is back at once.
!macro SKYKEEP_GIVE_UP
  ${If} $PassiveMode = 1
  ${AndIf} $SkykeepAgain != ""
    Exec $SkykeepAgain
    SetErrorLevel 2
    Quit
  ${EndIf}
  nsis_tauri_utils::StrReplace "$(failedToKillApp)" "{{product_name}}" "${PRODUCTNAME}"
  Pop $0
  Abort $0
!macroend

!macro SKYKEEP_LET_GO
  StrCpy $SkykeepProgram "$INSTDIR\${MAINBINARYNAME}.exe"
  Delete "$SkykeepProgram.old" ; one moved aside before, still open then
  !insertmacro SKYKEEP_WAIT
  ${If} $R2 > 0
  ${AndIf} $R1 > 0
    ; Skykeep runs as well: asked as Tauri asks, in its words, but only Skykeep is closed.
    ${IfNot} ${Silent}
    ${AndIf} $PassiveMode <> 1
      nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${PRODUCTNAME}"
      Pop $0
      ${If} ${Cmd} `MessageBox MB_OKCANCEL "$0" IDCANCEL`
        Abort
      ${EndIf}
    ${EndIf}
    !insertmacro SKYKEEP_HOLDERS 1
    !insertmacro SKYKEEP_WAIT
  ${EndIf}
  ${If} $R2 > 0
    ${If} $R1 > 0
      !insertmacro SKYKEEP_GIVE_UP
    ${EndIf}
    ; Only others, and they stay (a scanner's service can keep it open for hours). Windows lets
    ; a file that is being read be renamed when its reader allows that, as scanners do: they
    ; keep the old one, and the new one is written beside it.
    ClearErrors
    Rename "$SkykeepProgram" "$SkykeepProgram.old"
    ${If} ${Errors}
      !insertmacro SKYKEEP_GIVE_UP
    ${EndIf}
    !ifdef __UNINSTALL__
      ; Gone at once: Tauri removes the folder before NSIS_HOOK_POSTUNINSTALL.
      Delete "$SkykeepProgram.old"
    !endif
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; An update from Skykeep itself (/R: open it afterwards, with /ARGS, as Tauri's own
  ; .onInstSuccess does) opens it again when it fails, too.
  ${GetOptions} $CMDLINE "/R" $0
  ${IfNot} ${Errors}
    ${GetOptions} $CMDLINE "/ARGS" $0
    StrCpy $SkykeepAgain '"$INSTDIR\${MAINBINARYNAME}.exe" $0'
  ${EndIf}
  !insertmacro SKYKEEP_LET_GO
!macroend

; The setup failed, in the hook above or later in Tauri's script (silent: at once; with its
; window: as that is closed). The version from before is put back if it was moved aside, and
; opened again if Skykeep left for this update.
Function .onInstFailed
  ${If} $SkykeepProgram != ""
  ${AndIfNot} ${FileExists} "$SkykeepProgram"
    Rename "$SkykeepProgram.old" "$SkykeepProgram"
  ${EndIf}
  ${If} $SkykeepAgain != ""
    Exec $SkykeepAgain
  ${EndIf}
FunctionEnd

; After Tauri's own shortcuts, and on the same terms: not on an update or with /NS, but always
; when moving over from the MSI.
!macro NSIS_HOOK_POSTINSTALL
  Delete "$SkykeepProgram.old" ; moved aside above; if it is still open, the next setup's
  ${If} $WixMode = 1
  ${OrIf} $UpdateMode <> 1
    ${If} $NoShortcutMode <> 1
    ${OrIf} $WixMode = 1
      !insertmacro SKYKEEP_MENU
      CreateDirectory "$R9"
      ; "Skykeep" itself stamped with the identifier too, as the process says it (taskbar.rs):
      ; toasts and the main window are attributed to that entry, whatever Tauri's template did.
      ${If} ${FileExists} "$R9\${PRODUCTNAME}.lnk"
        !insertmacro SKYKEEP_LNK_APP_ID "$R9\${PRODUCTNAME}.lnk" "${BUNDLEID}"
      ${EndIf}
      !insertmacro SKYKEEP_APP_SHORTCUT "Notes" "notes" "Notes from iCloud, on this computer"
      !insertmacro SKYKEEP_APP_SHORTCUT "Reminders" "reminders" "Reminders from iCloud, on this computer"
      !insertmacro SKYKEEP_APP_SHORTCUT "Calendar" "calendar" "Your iCloud calendars, on this computer"
      !insertmacro SKYKEEP_APP_SHORTCUT "Contacts" "contacts" "Your iCloud contacts, on this computer"
      !insertmacro SKYKEEP_APP_SHORTCUT "Drive" "drive" "iCloud Drive, on this computer"
      !insertmacro SKYKEEP_APP_SHORTCUT "Photos" "photos" "iCloud Photos, on this computer"
    ${EndIf}
  ${Else}
    ; An update keeps the shortcuts as the person left them, made again only where they are, so
    ; each carries its app's own icon (0.1.15 brought them; before, every one showed Skykeep's).
    !insertmacro SKYKEEP_MENU
    !insertmacro SKYKEEP_APP_SHORTCUT_AGAIN "Notes" "notes" "Notes from iCloud, on this computer"
    !insertmacro SKYKEEP_APP_SHORTCUT_AGAIN "Reminders" "reminders" "Reminders from iCloud, on this computer"
    !insertmacro SKYKEEP_APP_SHORTCUT_AGAIN "Calendar" "calendar" "Your iCloud calendars, on this computer"
    !insertmacro SKYKEEP_APP_SHORTCUT_AGAIN "Contacts" "contacts" "Your iCloud contacts, on this computer"
    !insertmacro SKYKEEP_APP_SHORTCUT_AGAIN "Drive" "drive" "iCloud Drive, on this computer"
    !insertmacro SKYKEEP_APP_SHORTCUT_AGAIN "Photos" "photos" "iCloud Photos, on this computer"
  ${EndIf}
!macroend

; After Tauri has taken "Skykeep" away, and like it, kept on an update.
; iCloud Drive in File Explorer gone with Skykeep: no longer a cloud folder in Explorer's
; navigation pane (Nextcloud's stayed registered after uninstall, #3562). Before the program
; is removed, since it is what unregisters it; never on an update, which keeps the folder.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --forget-cloud-folders'
  ${EndIf}
  ; Tauri's uninstaller makes the same check.
  !insertmacro SKYKEEP_LET_GO
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ; Send to → iPhone (Skykeep), which Skykeep keeps in this person's Send To folder
    ; (src-tauri/src/send.rs).
    Delete "$SENDTO\iPhone (Skykeep).lnk"
    ; The address a press on a reminder's toast opens, which Skykeep registers for this person
    ; (src-tauri/src/alerts.rs, offer_answers).
    DeleteRegKey HKCU "Software\Classes\skykeep-alert"
    !insertmacro SKYKEEP_MENU
    !insertmacro SKYKEEP_APP_SHORTCUT_GONE "Notes"
    !insertmacro SKYKEEP_APP_SHORTCUT_GONE "Reminders"
    !insertmacro SKYKEEP_APP_SHORTCUT_GONE "Calendar"
    !insertmacro SKYKEEP_APP_SHORTCUT_GONE "Contacts"
    !insertmacro SKYKEEP_APP_SHORTCUT_GONE "Drive"
    !insertmacro SKYKEEP_APP_SHORTCUT_GONE "Photos"
    !if "${STARTMENUFOLDER}" != ""
      RMDir "$R9"
    !endif
  ${EndIf}
!macroend
