; The installer for Windows. scripts/ci/package-windows.sh runs it with NSIS and fills in:
;   VERSION  the version of Ferro
;   PROGRAM  the folder with everything to install
;   FILES    a list of these files, made from that folder
;   TARGET   the installer to write
;
; It installs for one person and needs no administrator. setup.exe /S asks nothing, and /D=C:\folder
; as the last option chooses the folder.

; Ferro is only for 64 bits, so the installer is too.
Target amd64-unicode
ManifestDPIAware true
ManifestSupportedOS Win10
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 32
AllowSkipFiles off

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh
!include WinMessages.nsh
!include "${FILES}"

!define KEY "Software\Ferro"
!define APPS_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ferro"

Name "Ferro"
OutFile "${TARGET}"
BrandingText "Ferro ${VERSION}"
InstallDir "$LOCALAPPDATA\Programs\Ferro"
InstallDirRegKey HKCU "${KEY}" "Folder"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Ferro"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Installs Ferro"
VIAddVersionKey "CompanyName" "SecCodeSmith"
VIAddVersionKey "LegalCopyright" "MIT licence"

!define MUI_ICON "ferro.ico"
!define MUI_UNICON "ferro.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "ferro-installer.bmp"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_NOAUTOCLOSE
!define MUI_FINISHPAGE_RUN "$INSTDIR\ferro.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Ferro"

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Says why it stops. Without a person to read it, only the exit code 2 says that it failed.
!macro Refuse TEXT
  DetailPrint "${TEXT}"
  MessageBox MB_OK|MB_ICONSTOP "${TEXT}" /SD IDOK
  SetErrorLevel 2
  Abort
!macroend

; What the installer and the uninstaller both need. UN is "un." for the uninstaller.
!macro SharedFunctions UN

; Waits until no Ferro from the folder $R0 runs: Windows lets nobody write to a running program.
Function ${UN}WaitForEnd
  Push $0
  ${Do}
    StrCpy $1 ""
    ${If} ${FileExists} "$R0\ferro.exe"
      ClearErrors
      FileOpen $0 "$R0\ferro.exe" a
      ${If} ${Errors}
        StrCpy $1 "Ferro"
      ${Else}
        FileClose $0
      ${EndIf}
    ${EndIf}
    ${If} ${FileExists} "$R0\bin\ferro-console.exe"
      ClearErrors
      FileOpen $0 "$R0\bin\ferro-console.exe" a
      ${If} ${Errors}
        StrCpy $1 "ferro-console"
      ${Else}
        FileClose $0
      ${EndIf}
    ${EndIf}
    ${If} $1 == ""
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$1 is running. Close it, and then try again." /SD IDCANCEL IDRETRY +3
      SetErrorLevel 2
      Abort "$1 is running."
  ${Loop}
  Pop $0
FunctionEnd

; The person's PATH can be longer than a text in NSIS, which would cut it and so destroy it. So it
; stays in memory of Windows, and only Windows itself works on it.
;
; In:  $R0 a folder
; Out: $0 the open key, or 0 if PATH cannot be changed safely
;      $1 the type of the value
;      $3 the address of ";PATH;", with room for the folder
;      $5 the address of ";folder;" in it, or 0
Function ${UN}ReadPath
  System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "Environment", i 0, i 0x2001F, *p 0 r0) i .r4'
  ${If} $4 <> 0
    StrCpy $0 0
    Return
  ${EndIf}
  System::Call 'advapi32::RegQueryValueExW(p r0, w "Path", p 0, *i 0 r1, p 0, *i 0 r2) i .r4'
  ${If} $4 = 2 ; There is none yet.
    StrCpy $1 2
    StrCpy $2 0
  ${ElseIf} $4 <> 0
  ${OrIf} $1 < 1
  ${OrIf} $1 > 2 ; It is no text.
    Goto give_up
  ${EndIf}
  StrLen $4 $R0
  IntOp $4 $4 * 2
  IntOp $4 $4 + $2
  IntOp $4 $4 + 16
  System::Alloc $4 ; It is filled with zeros.
  Pop $3
  ${If} $3 P= 0
    Goto give_up
  ${EndIf}
  System::Call 'kernel32::lstrcatW(p r3, w ";")'
  ${If} $2 > 0
    IntPtrOp $6 $3 + 2
    System::Call 'advapi32::RegQueryValueExW(p r0, w "Path", p 0, p 0, p r6, *i r2 r2) i .r4'
    ${If} $4 <> 0
      System::Free $3
      Goto give_up
    ${EndIf}
  ${EndIf}
  System::Call 'kernel32::lstrcatW(p r3, w ";")'
  System::Call 'shlwapi::StrStrIW(p r3, w ";$R0;") p .r5'
  Return
give_up:
  System::Call 'advapi32::RegCloseKey(p r0)'
  StrCpy $0 0
FunctionEnd

; Writes the text after the first ";" as PATH. $4 is 0 if it worked.
Function ${UN}WritePath
  IntPtrOp $6 $3 + 2
  System::Call 'kernel32::lstrlenW(p r6) i .r7'
  ${If} $7 = 0
    System::Call 'advapi32::RegDeleteValueW(p r0, w "Path") i .r4'
  ${Else}
    IntOp $7 $7 + 1
    IntOp $7 $7 * 2
    System::Call 'advapi32::RegSetValueExW(p r0, w "Path", i 0, i r1, p r6, i r7) i .r4'
  ${EndIf}
  ; New terminals see it at once.
  SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=2000
FunctionEnd

Function ${UN}ClosePath
  System::Free $3
  System::Call 'advapi32::RegCloseKey(p r0)'
FunctionEnd

!macroend
!insertmacro SharedFunctions ""
!insertmacro SharedFunctions "un."

Function AddToPath
  StrCpy $R0 "$INSTDIR\bin"
  ; These two have a meaning in PATH.
  StrLen $2 $R0
  ${DoWhile} $2 > 0
    IntOp $2 $2 - 1
    StrCpy $3 $R0 1 $2
    ${If} $3 == ";"
    ${OrIf} $3 == "%"
      Goto failed
    ${EndIf}
  ${Loop}
  Call ReadPath
  ${If} $0 P= 0
    Goto failed
  ${EndIf}
  ${If} $5 P<> 0 ; The person has it there already, so it is not ours to remove.
    Call ClosePath
    Return
  ${EndIf}
  ; "a;b;" has its last ";" already, and an empty PATH needs none.
  System::Call 'kernel32::lstrlenW(p r3) i .r4'
  IntOp $4 $4 - 2
  IntOp $4 $4 * 2
  IntPtrOp $4 $4 + $3
  System::Call '*$4(&i2 .r6)'
  ${If} $6 = 59
    IntPtrOp $4 $4 + 2
    System::Call '*$4(&i2 0)'
  ${EndIf}
  System::Call 'kernel32::lstrcatW(p r3, w R0)'
  Call WritePath
  Call ClosePath
  ${If} $4 = 0
    WriteRegStr HKCU "${KEY}" "Path" $R0
    Return
  ${EndIf}
failed:
  DetailPrint "PATH was not changed."
  MessageBox MB_OK|MB_ICONEXCLAMATION "PATH could not be changed. You can add this folder yourself:$\r$\n$R0" /SD IDOK
FunctionEnd

Function un.RemoveFromPath
  ReadRegStr $R0 HKCU "${KEY}" "Path"
  ${If} $R0 == ""
    Return
  ${EndIf}
  Call un.ReadPath
  ${If} $0 P= 0
    Return
  ${EndIf}
  ${If} $5 P<> 0
    ; Everything after ";folder" moves to its place.
    StrLen $4 $R0
    IntOp $4 $4 + 1
    IntOp $4 $4 * 2
    IntPtrOp $4 $4 + $5
    System::Call 'kernel32::lstrlenW(p r4) i .r6'
    IntOp $6 $6 + 1
    IntOp $6 $6 * 2
    System::Call 'kernel32::RtlMoveMemory(p r5, p r4, i r6)'
    ; The last ";" is ours too.
    System::Call 'kernel32::lstrlenW(p r3) i .r4'
    ${If} $4 > 1
      IntOp $4 $4 - 1
      IntOp $4 $4 * 2
      IntPtrOp $4 $4 + $3
      System::Call '*$4(&i2 0)'
    ${EndIf}
    Call un.WritePath
  ${EndIf}
  Call un.ClosePath
FunctionEnd

Section "Ferro" SectionFerro
  SectionIn RO

  ; An older version goes first, wherever it is. Settings and the history of jobs stay.
  ReadRegStr $R0 HKCU "${KEY}" "Folder"
  StrCpy $R9 $R0
  ${If} $R0 != ""
  ${AndIf} ${FileExists} "$R0\uninstall.exe"
    Call WaitForEnd
    DetailPrint "Removing the older version"
    ClearErrors
    ExecWait '"$R0\uninstall.exe" /S /UPGRADE _?=$R0' $0
    ${If} ${Errors}
    ${OrIf} $0 <> 0
      !insertmacro Refuse "The older version could not be removed from $R0."
    ${EndIf}
    Delete "$R0\uninstall.exe"
    ${If} $R0 != $INSTDIR
      RMDir "$R0"
    ${EndIf}
  ${EndIf}

  ; Nothing of the person is ever replaced.
  ${If} $R9 != $INSTDIR
    StrCpy $R1 ""
    !insertmacro FindOtherFiles
    ${If} $R1 != ""
      !insertmacro Refuse "$INSTDIR has a file $R1 that is not from Ferro. Choose another folder."
    ${EndIf}
  ${Else}
    StrCpy $R0 $INSTDIR
    Call WaitForEnd
  ${EndIf}

  CreateDirectory "$INSTDIR"
  ClearErrors
  GetTempFileName $0 "$INSTDIR"
  ${If} ${Errors}
    !insertmacro Refuse "You may not write to $INSTDIR. Choose another folder."
  ${EndIf}
  Delete $0

  ; First of all the way back, in case something goes wrong later.
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${KEY}" "Folder" "$INSTDIR"
  WriteRegStr HKCU "${APPS_KEY}" "DisplayName" "Ferro"
  WriteRegStr HKCU "${APPS_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${APPS_KEY}" "DisplayIcon" "$INSTDIR\ferro.exe"
  WriteRegStr HKCU "${APPS_KEY}" "Publisher" "SecCodeSmith"
  WriteRegStr HKCU "${APPS_KEY}" "URLInfoAbout" "https://github.com/SecCodeSmith/ferro-manager"
  WriteRegStr HKCU "${APPS_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APPS_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${APPS_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${APPS_KEY}" "EstimatedSize" "${INSTALLED_KILOBYTES}"
  WriteRegDWORD HKCU "${APPS_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APPS_KEY}" "NoRepair" 1

  !insertmacro InstallFiles

  ; The programs start in the folder of the person.
  SetOutPath "$PROFILE"
  CreateShortcut "$SMPROGRAMS\Ferro.lnk" "$INSTDIR\ferro.exe" "" "" "" "" "" "Two-panel file manager"
  CreateShortcut "$SMPROGRAMS\Ferro in the terminal.lnk" "$INSTDIR\bin\ferro-console.exe" "" "" "" "" "" "Two-panel file manager for the terminal"
SectionEnd

Section /o "Add ferro-console to PATH" SectionPath
  Call AddToPath
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SectionFerro} "The app for the desktop and the one for the terminal."
  !insertmacro MUI_DESCRIPTION_TEXT ${SectionPath} "Then the command ferro-console works in every new terminal."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    !insertmacro Refuse "Ferro needs Windows 10 or 11 with 64 bits."
  ${EndIf}
  ; An update keeps the choice. /PATH is for installing without questions.
  ReadRegStr $0 HKCU "${KEY}" "Path"
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/PATH" $2
  ${IfNot} ${Errors}
  ${OrIf} $0 != ""
    !insertmacro SelectSection ${SectionPath}
  ${EndIf}
FunctionEnd

Section Uninstall
  StrCpy $R0 $INSTDIR
  Call un.WaitForEnd
  ; Only the files that the installer brought, and only folders that are empty then.
  !insertmacro RemoveFiles
  Call un.RemoveFromPath
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/UPGRADE" $2
  ${If} ${Errors} ; After an upgrade the entries in the Start menu stay where the person put them.
    Delete "$SMPROGRAMS\Ferro.lnk"
    Delete "$SMPROGRAMS\Ferro in the terminal.lnk"
  ${EndIf}
  DeleteRegKey HKCU "${APPS_KEY}"
  DeleteRegValue HKCU "${KEY}" "Folder"
  DeleteRegValue HKCU "${KEY}" "Path"
  DeleteRegKey /ifempty HKCU "${KEY}"
  Delete "$INSTDIR\uninstall.exe"
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
SectionEnd
