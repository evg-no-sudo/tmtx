; SPDX-License-Identifier: GPL-3.0-or-later
Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "x64.nsh"
Name "TMTX ${VERSION}"
OutFile "${OUTPUT}"
SetCompressor zlib
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TMTX"
!insertmacro MUI_PAGE_LICENSE "${STAGE}/LICENSE"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "Spanish"

Function .onInit
  ${IfNot} ${RunningX64}
    Abort
  ${EndIf}
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\TMTX\${VERSION}"
FunctionEnd

Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${STAGE}/LICENSE"
  File "${STAGE}/THIRD-PARTY.txt"
  File "${STAGE}/libgcc_s_seh-1.dll"
  File "${STAGE}/libstdc++-6.dll"
  File "${STAGE}/libwinpthread-1.dll"
  File "${STAGE}/libmpv-2.dll"
  File "${STAGE}/vulkan-1.dll"
  File "${STAGE}/ffmpeg.exe"
  File "${STAGE}/gpgv.exe"
  File "${STAGE}/release.gpg"
  ; Remove the optional speech helper installed by older versions.
  Delete "$INSTDIR\tmtx-speech-gpu.exe"
  File "${STAGE}/tmtx.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\TMTX.lnk" "$INSTDIR\tmtx.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "TMTX"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\tmtx.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  StrCmp $INSTDIR "$LOCALAPPDATA\Programs\TMTX\${VERSION}" 0 done
  ClearErrors
  Delete "$INSTDIR\tmtx.exe"
  IfErrors locked
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  StrCmp $0 $INSTDIR 0 files
  Delete "$SMPROGRAMS\TMTX.lnk"
  DeleteRegKey HKCU "${KEY}"
files:
  Delete "$INSTDIR\tmtx-speech-gpu.exe"
  Delete "$INSTDIR\libgcc_s_seh-1.dll"
  Delete "$INSTDIR\libstdc++-6.dll"
  Delete "$INSTDIR\libwinpthread-1.dll"
  Delete "$INSTDIR\libmpv-2.dll"
  Delete "$INSTDIR\vulkan-1.dll"
  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\gpgv.exe"
  Delete "$INSTDIR\release.gpg"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD-PARTY.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  RMDir "$LOCALAPPDATA\Programs\TMTX"
  Goto done
locked:
  MessageBox MB_OK|MB_ICONEXCLAMATION "Close TMTX and try again." /SD IDOK
  SetErrorLevel 1
done:
SectionEnd
