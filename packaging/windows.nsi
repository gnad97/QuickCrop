Unicode true
!include "FileFunc.nsh"
!include "LogicLib.nsh"
Name "QuickCrop"
OutFile "QuickCrop-windows.exe"
InstallDir "$LOCALAPPDATA\Programs\QuickCrop"
RequestExecutionLevel user
SilentInstall silent
SetCompressor /SOLID lzma
ShowInstDetails nevershow

Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  System::Call 'kernel32::GetCurrentProcess() p.r0'
  System::Call 'kernel32::IsWow64Process2(p r0, *i .r1, *i .r2) i.r3'
  ${If} $3 != 1
    Goto unsupported
  ${EndIf}
  ClearErrors
  ${If} $2 == 0xAA64
    File /oname=QuickCrop.exe "QuickCrop-ARM64.exe"
  ${ElseIf} $2 == 0x8664
    File /oname=QuickCrop.exe "QuickCrop-x64.exe"
  ${Else}
    unsupported:
    MessageBox MB_OK|MB_ICONSTOP "QuickCrop requires Windows 10 or later on x64 or ARM64." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  IfErrors failed
  ; Updates extract into a private temporary directory. The running app swaps files.
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} "$0" "/EXTRACT" $1
  IfErrors install
  Quit
  install:
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\QuickCrop.lnk" "$INSTDIR\QuickCrop.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QuickCrop" "DisplayName" "QuickCrop"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QuickCrop" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  Exec '"$INSTDIR\QuickCrop.exe" --settings'
  IfErrors failed
  Quit
  failed:
  SetErrorLevel 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$INSTDIR\QuickCrop.exe"
  IfErrors 0 +3
    MessageBox MB_OK "Quit QuickCrop before uninstalling."
    Abort
  Delete "$SMPROGRAMS\QuickCrop.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "QuickCrop"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QuickCrop"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
