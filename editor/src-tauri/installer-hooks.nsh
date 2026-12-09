; Installer hooks for Tauri's NSIS template.
;
; Tauri installs the editor, and bundle.resources in tauri.conf.json carries the
; daemon, run-hidden.vbs, the hook template and the shipped data beside it.
; This file adds what Tauri cannot know about:
;
;   * where DCS saves to, so the hook goes into the right Scripts\Hooks and the
;     programs build the catalogue from the right DCS-BIOS
;   * where profiles and the catalogue are written, which is not the install
;     folder, because each install replaces that
;   * the DCS hook itself, with DSC_DIR filled in, and its removal
;   * not starting at all while DCS, the daemon or the editor is running
;   * not replacing dcs-signal.exe while DCS has it running
;   * the optional C-130J CNI-MU tool, and the Export.lua line it needs
;
; The two folders are recorded under HKCU\Software\DCS Signal Converter, which
; dsc-config's paths module reads. Keep the names in step with it.

!include TextFunc.nsh

!define DSC_KEY "Software\DCS Signal Converter"
!define DSC_DAEMON "dcs-signal.exe"
!define DSC_EDITOR "DCS Signal Converter.exe"
!define DSC_DCS "DCS.exe"
!define DSC_HOOK "dcs-signal-hook.lua"
!define DSC_FOLDER "DCS Signal Converter"
; FOLDERID_SavedGames
!define DSC_SAVED_GAMES_ID "{4C5C32FF-BB9D-43b0-B5B4-2D72E54EAAA4}"

Var DscSavedGames
Var DscDcsDir
Var DscDataDir

; ---------------------------------------------------------------- C-130J CNI
;
; The optional C-130J CNI-MU screen tool (docs/SOURCES.md). A page before the
; install asks whether to install it, and setup copies it into
; Scripts\DSC-Sources. A page after the install shows the one Export.lua line
; it needs, with a button to copy it.
;
; Setup never opens Export.lua. Other tools write that file too, and an edit
; that goes wrong there breaks every one of them and lands on us as a support
; question. The user adds the line, and deletes it to purge.
;
; The answer is kept under DSC_KEY as CniTool, so an update asks with the
; last answer ticked and a silent update keeps it. The pages are macros, so
; the template inserts them where its page list and $PassiveMode exist.

!include nsDialogs.nsh

!define DSC_CNI "C-130J-CNI"
!define DSC_CNI_LINE "pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Sources\C-130J-CNI\dsc-cni.lua]]); end,nil)"

Var DscCniWanted
Var DscCniAsked
Var DscCniBox
Var DscCniText

; What was answered last time, unless the page has asked already.
!macro DSC_CNI_REMEMBERED
  ${If} $DscCniAsked != 1
    ReadRegStr $DscCniWanted HKCU "${DSC_KEY}" "CniTool"
  ${EndIf}
!macroend

!macro DSC_CNI_CHOICE_PAGE
  Page custom DscCniPage DscCniPageLeave

  Function DscCniPage
    !insertmacro DSC_CNI_REMEMBERED
    ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
    !insertmacro MUI_HEADER_TEXT "Optional: C-130J CNI-MU screens" "Only for flying the C-130J with an MCDU."
    nsDialogs::Create 1018
    Pop $0
    ${NSD_CreateLabel} 0 0 100% 48u "DCS-BIOS does not export the text on the C-130J's CNI-MU screens. This optional tool reads them inside DCS and sends them to DCS Signal Converter, so an MCDU can show all three.$\r$\n$\r$\nIt goes into Scripts\DSC-Sources in your DCS Saved Games folder, and needs one line added to Export.lua. Setup shows you the line after the install."
    Pop $0
    ${NSD_CreateCheckbox} 0 56u 100% 12u "Install the C-130J CNI-MU screen tool"
    Pop $DscCniBox
    ${If} $DscCniWanted == 1
      ${NSD_Check} $DscCniBox
    ${EndIf}
    nsDialogs::Show
  FunctionEnd

  Function DscCniPageLeave
    ${NSD_GetState} $DscCniBox $0
    ${If} $0 == ${BST_CHECKED}
      StrCpy $DscCniWanted 1
    ${Else}
      StrCpy $DscCniWanted 0
    ${EndIf}
    StrCpy $DscCniAsked 1
  FunctionEnd
!macroend

!macro DSC_CNI_LINE_PAGE
  Page custom DscCniLinePage

  Function DscCniLinePage
    ${If} $DscCniWanted != 1
    ${OrIf} $PassiveMode = 1
      Abort
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "Add one line to Export.lua" "Setup does not change Export.lua. You add the line."
    nsDialogs::Create 1018
    Pop $0
    ${NSD_CreateLabel} 0 0 100% 30u "Open this file in a text editor:$\r$\n$DscDcsDir\Scripts\Export.lua$\r$\nand add this line at the end, below the DCS-BIOS line:"
    Pop $0
    ${NSD_CreateText} 0 34u 100% 13u "${DSC_CNI_LINE}"
    Pop $DscCniText
    SendMessage $DscCniText ${EM_SETREADONLY} 1 0
    ${NSD_CreateButton} 0 52u 60u 15u "Copy"
    Pop $0
    ${NSD_OnClick} $0 DscCniCopy
    ${NSD_CreateLabel} 0 76u 100% 48u "If the line is already there from an earlier install, there is nothing to do. The screens show from the next mission you start.$\r$\n$\r$\nTo remove the tool, delete the line, then run setup again and untick it, or uninstall."
    Pop $0
    nsDialogs::Show
  FunctionEnd

  ; Through the box's own copy, so nothing but the line reaches the clipboard.
  Function DscCniCopy
    Pop $0
    SendMessage $DscCniText ${EM_SETSEL} 0 -1
    SendMessage $DscCniText ${WM_COPY} 0 0
    SendMessage $0 ${WM_SETTEXT} 0 "STR:Copied"
  FunctionEnd
!macroend

; Copy the tool in, or take it out if it was installed and is now unticked.
; Replaced whole, so a file a release dropped does not linger. A folder setup
; did not install is never removed.
!macro DSC_CNI_INSTALL
  !insertmacro DSC_CNI_REMEMBERED
  StrCpy $8 "$DscDcsDir\Scripts\DSC-Sources\${DSC_CNI}"
  ${If} $DscCniWanted == 1
    RMDir /r "$8"
    CreateDirectory "$8"
    ClearErrors
    CopyFiles /SILENT "$INSTDIR\sources\${DSC_CNI}\*.*" "$8"
    ${If} ${Errors}
      StrCpy $DscCniWanted 0
      DetailPrint "Could not copy the C-130J CNI-MU tool to $8"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Setup could not copy the C-130J CNI-MU tool to$\r$\n$8$\r$\n$\r$\nThe C-130J's CNI-MU screens will stay blank until it is there." /SD IDOK
    ${Else}
      DetailPrint "C-130J CNI-MU tool installed in $8"
      WriteRegStr HKCU "${DSC_KEY}" "CniTool" "1"
    ${EndIf}
  ${Else}
    ReadRegStr $9 HKCU "${DSC_KEY}" "CniTool"
    ${If} $9 == 1
      RMDir /r "$8"
      RMDir "$DscDcsDir\Scripts\DSC-Sources"
      DetailPrint "C-130J CNI-MU tool removed; its line in Export.lua can be deleted"
    ${EndIf}
    WriteRegStr HKCU "${DSC_KEY}" "CniTool" "0"
  ${EndIf}
!macroend

; The user's Saved Games folder, asked of Windows because users move it.
!macro DSC_SAVED_GAMES
  System::Call 'shell32::SHGetKnownFolderPath(g "${DSC_SAVED_GAMES_ID}", i 0, p 0, *p .r1) i .r2'
  ${If} $2 = 0
    System::Call '*$1(&w${NSIS_MAX_STRLEN} .s)'
    Pop $DscSavedGames
  ${Else}
    StrCpy $DscSavedGames "$PROFILE\Saved Games"
  ${EndIf}
  System::Call 'ole32::CoTaskMemFree(p r1)'
!macroend

; Before the first page, ask for DCS, the daemon and the editor to be closed.
;
; Asked up front rather than at the install step, so nobody clicks through
; every page to be told at the end, and so an update never lands under a
; running daemon: it reconciles profiles when it starts, and one already
; running goes on flying the old files until something makes it reload.
; Closing DCS is what closes the daemon, and a hook DCS has loaded is only
; replaced by a restart, so DCS is the one named first.
;
; Nothing is killed here. The checks in the install and uninstall sections
; still run, and they are the only ones a silent install reaches, since it
; has no GUI to initialise.
;
; Found with tasklist rather than nsis_tauri_utils: Tauri's template adds its
; plugin folder after including this file, and a function body is compiled
; where it stands. A match is a CSV row, which starts with a quote; no match
; is a message in the system's language, which never does.
!define MUI_CUSTOMFUNCTION_GUIINIT DscCheckRunning
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.DscCheckRunning

; $R0 is 1 when a process of this image name is running, else 0.
!macro DSC_IS_RUNNING image
  nsExec::ExecToStack 'tasklist /NH /FO CSV /FI "IMAGENAME eq ${image}"'
  Pop $R0
  Pop $R2
  StrCpy $R2 $R2 1
  ${If} $R2 == '"'
    StrCpy $R0 1
  ${Else}
    StrCpy $R0 0
  ${EndIf}
!macroend

!macro DSC_CHECK_RUNNING
  dsc_running_check:
  StrCpy $R1 ""
  !insertmacro DSC_IS_RUNNING "${DSC_DCS}"
  ${If} $R0 = 1
    StrCpy $R1 "$R1$\r$\n    DCS World"
  ${EndIf}
  !insertmacro DSC_IS_RUNNING "${DSC_DAEMON}"
  ${If} $R0 = 1
    StrCpy $R1 "$R1$\r$\n    DCS Signal Converter (running with DCS)"
  ${EndIf}
  !insertmacro DSC_IS_RUNNING "${DSC_EDITOR}"
  ${If} $R0 = 1
    StrCpy $R1 "$R1$\r$\n    DCS Signal Converter editor"
  ${EndIf}
  ${If} $R1 != ""
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Close these before continuing:$\r$\n$R1$\r$\n$\r$\nThen choose Retry." IDRETRY dsc_running_check
    Quit
  ${EndIf}
!macroend

Function DscCheckRunning
  !insertmacro DSC_CHECK_RUNNING
FunctionEnd

Function un.DscCheckRunning
  !insertmacro DSC_CHECK_RUNNING
FunctionEnd

; Wait for the daemon to go before its files are replaced or removed. It runs
; while DCS does, and killing it would leave whatever it lit on the panels.
; A silent install has no one to ask, so it stops it.
;
; Inserted once in the install section and once in the uninstall section, so
; its labels are never seen twice in one scope.
!macro DSC_WAIT_FOR_DAEMON
  dsc_daemon_check:
  nsis_tauri_utils::FindProcess "${DSC_DAEMON}"
  Pop $R0
  ${If} $R0 = 0
    ${If} ${Silent}
      nsis_tauri_utils::KillProcess "${DSC_DAEMON}"
      Pop $R0
    ${Else}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "DCS Signal Converter is running, most likely because DCS World is.$\r$\n$\r$\nClose DCS World, then choose Retry." IDRETRY dsc_daemon_check
      Abort
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DSC_WAIT_FOR_DAEMON

  ; Clear what an earlier install shipped, so installing over it without
  ; uninstalling first leaves nothing behind that this release dropped: a
  ; retired default in data\defaults would otherwise go on being seeded.
  ; Only shipped files live here; everything written is under DataDir.
  ; The folders go whole. Top-level files are named, since the install folder
  ; may be one the user chose with other things in it; when a release stops
  ; shipping a top-level file, keep its name in this list.
  RMDir /r "$INSTDIR\data"
  RMDir /r "$INSTDIR\hook"
  Delete "$INSTDIR\${DSC_DAEMON}"
  RMDir /r "$INSTDIR\sources"
  Delete "$INSTDIR\run-hidden.vbs"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro DSC_SAVED_GAMES

  ; An earlier install already asked. Keep its answers while the DCS folder
  ; is still there, so an update never asks again.
  ReadRegStr $DscDcsDir HKCU "${DSC_KEY}" "DcsDir"
  ReadRegStr $DscDataDir HKCU "${DSC_KEY}" "DataDir"
  ${If} $DscDcsDir == ""
  ${OrIf} $DscDataDir == ""
  ${OrIfNot} ${FileExists} "$DscDcsDir\*.*"
    Call DscChooseFolders
  ${EndIf}

  WriteRegStr HKCU "${DSC_KEY}" "DcsDir" "$DscDcsDir"
  WriteRegStr HKCU "${DSC_KEY}" "DataDir" "$DscDataDir"
  CreateDirectory "$DscDataDir"
  DetailPrint "DCS saves to $DscDcsDir"
  DetailPrint "Profiles and catalogue in $DscDataDir"

  ; The hook, from the template, pointed at this install.
  CreateDirectory "$DscDcsDir\Scripts\Hooks"
  ClearErrors
  FileOpen $3 "$INSTDIR\hook\${DSC_HOOK}" r
  FileOpen $4 "$DscDcsDir\Scripts\Hooks\${DSC_HOOK}" w
  ${IfNot} ${Errors}
    dsc_hook_line:
      FileRead $3 $5
      IfErrors dsc_hook_done
      nsis_tauri_utils::StrReplace "$5" "DSC_DIR" "$INSTDIR"
      Pop $5
      FileWrite $4 $5
      Goto dsc_hook_line
    dsc_hook_done:
    DetailPrint "DCS hook installed in $DscDcsDir\Scripts\Hooks"
    ; DCS loads hooks once, at launch, so a running DCS keeps the old one.
    nsis_tauri_utils::FindProcess "DCS.exe"
    Pop $R0
    ${If} $R0 = 0
      DetailPrint "DCS World is running; it picks up the new hook when restarted"
      MessageBox MB_OK|MB_ICONINFORMATION "DCS World is running. Restart it so it picks up the updated DCS Signal Converter hook." /SD IDOK
    ${EndIf}
  ${Else}
    DetailPrint "Could not write the DCS hook to $DscDcsDir\Scripts\Hooks"
    MessageBox MB_OK|MB_ICONEXCLAMATION "Setup could not write the DCS hook to$\r$\n$DscDcsDir\Scripts\Hooks$\r$\n$\r$\nDCS Signal Converter will not start with DCS until it is there." /SD IDOK
  ${EndIf}
  FileClose $3
  FileClose $4

  !insertmacro DSC_CNI_INSTALL
!macroend

; Where DCS saves, and where profiles go.
;
; DCS saves to Saved Games\DCS unless its install carries dcs_variant.txt,
; which makes it Saved Games\DCS.<variant>. Only the plain case, with a Config
; folder DCS has already made, is taken without asking. Anything else, a
; variant, a folder not found or DCS never run, and the user is asked for both
; folders rather than have either assumed. A silent install takes the best
; guess.
Function DscChooseFolders
  StrCpy $6 "DCS"
  StrCpy $7 ""
  ReadRegStr $1 HKCU "Software\Eagle Dynamics\DCS World" "Path"
  ${If} $1 != ""
  ${AndIf} ${FileExists} "$1\dcs_variant.txt"
    ClearErrors
    FileOpen $2 "$1\dcs_variant.txt" r
    ${IfNot} ${Errors}
      FileRead $2 $3
      FileClose $2
      ${TrimNewLines} "$3" $3
      ${If} $3 != ""
        StrCpy $6 "DCS.$3"
        StrCpy $7 "DCS World is set to save to a folder of its own, $6."
      ${EndIf}
    ${EndIf}
  ${EndIf}
  StrCpy $DscDcsDir "$DscSavedGames\$6"
  StrCpy $DscDataDir "$DscSavedGames\${DSC_FOLDER}"

  ${If} $7 == ""
    ${If} ${FileExists} "$DscDcsDir\Config\*.*"
      Return
    ${EndIf}
    StrCpy $7 "$DscDcsDir does not look like a folder DCS World has saved to yet."
  ${EndIf}
  ${If} ${Silent}
    Return
  ${EndIf}

  MessageBox MB_OK|MB_ICONINFORMATION "Setup could not confirm where DCS World saves its settings.$\r$\n$\r$\n$7$\r$\n$\r$\nNext, choose the DCS folder in Saved Games: the one holding Config and Scripts, where DCS-BIOS is installed."
  nsDialogs::SelectFolderDialog "Choose the DCS folder in Saved Games (it holds Config and Scripts)" "$DscDcsDir"
  Pop $0
  ${If} $0 != "error"
  ${AndIf} $0 != ""
    StrCpy $DscDcsDir $0
  ${EndIf}

  MessageBox MB_YESNO|MB_ICONQUESTION "Keep your DCS Signal Converter profiles in$\r$\n$DscDataDir?$\r$\n$\r$\nChoose No to pick another folder." IDYES dsc_data_done
  CreateDirectory "$DscDataDir"
  nsDialogs::SelectFolderDialog "Choose where DCS Signal Converter keeps your profiles" "$DscDataDir"
  Pop $0
  ${If} $0 != "error"
  ${AndIf} $0 != ""
    StrCpy $DscDataDir $0
  ${EndIf}
  dsc_data_done:
FunctionEnd

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DSC_WAIT_FOR_DAEMON

  ReadRegStr $DscDcsDir HKCU "${DSC_KEY}" "DcsDir"
  ReadRegStr $DscDataDir HKCU "${DSC_KEY}" "DataDir"

  ; An update puts the hook straight back, so leave it.
  ${If} $UpdateMode <> 1
  ${AndIf} $DscDcsDir != ""
    Delete "$DscDcsDir\Scripts\Hooks\${DSC_HOOK}"
  ${EndIf}

  ; The CNI tool goes with the app. Its Export.lua line is the user's to
  ; delete: setup never edits that file, and the line does nothing without
  ; the folder.
  ReadRegStr $8 HKCU "${DSC_KEY}" "CniTool"
  ${If} $UpdateMode <> 1
  ${AndIf} $DscDcsDir != ""
  ${AndIf} $8 == 1
    RMDir /r "$DscDcsDir\Scripts\DSC-Sources\${DSC_CNI}"
    RMDir "$DscDcsDir\Scripts\DSC-Sources"
    MessageBox MB_OK|MB_ICONINFORMATION "The C-130J CNI-MU tool was removed. Its line in$\r$\n$DscDcsDir\Scripts\Export.lua$\r$\nnow does nothing, and you can delete it:$\r$\n$\r$\n${DSC_CNI_LINE}" /SD IDOK
  ${EndIf}

  ; The catalogue is rebuilt from DCS-BIOS whenever it is missing, so it goes.
  ; Profiles, pages and settings are the user's work and stay, unless they
  ; ask for app data to go. Each by name, since the folder may be one they
  ; chose and hold other things.
  ${If} $UpdateMode <> 1
  ${AndIf} $DscDataDir != ""
    RMDir /r "$DscDataDir\catalogue"
    RMDir /r "$DscDataDir\catalogue.building"
    RMDir /r "$DscDataDir\catalogue.old"
    Delete "$DscDataDir\catalogue.lock"
    ${If} $DeleteAppDataCheckboxState = 1
      RMDir /r "$DscDataDir\profiles"
      RMDir /r "$DscDataDir\pages"
      RMDir /r "$DscDataDir\user-devices"
      Delete "$DscDataDir\settings.json"
      DeleteRegKey HKCU "${DSC_KEY}"
    ${EndIf}
    RMDir "$DscDataDir"
  ${EndIf}
!macroend
