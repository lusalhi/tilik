; Installer Tilik untuk Windows. Dirangkai oleh tools/package/pack.py dengan NSIS.
;
; Pilihan saat dijalankan:
;   /S            tanpa jendela
;   /D=<folder>   tempat memasangnya, harus paling akhir dan tanpa tanda kutip
;   /STAGE        hanya keluarkan Tilik.exe ke folder itu. Dipakai Tilik saat memperbarui dirinya, lihat src/update.rs
;
; Dipasang untuk pengguna ini saja, di folder yang boleh ditulisi. Jadi tidak butuh izin admin, dan Tilik bisa
; mengganti dirinya sendiri.
Unicode true
ManifestDPIAware true
!ifdef CEPAT
  SetCompress off
!else
  SetCompressor /SOLID lzma
  SetCompressorDictSize 64
!endif
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include WinVer.nsh
!include x64.nsh

!define DAFTAR "Software\Microsoft\Windows\CurrentVersion\Uninstall\Tilik"
!define TAUTAN "Software\Classes\tilik"
!define SITUS "https://github.com/lusalhi/tilik"

Name "Tilik"
OutFile "${HASIL}"
InstallDir "$LOCALAPPDATA\Programs\Tilik"
InstallDirRegKey HKCU "${DAFTAR}" "InstallLocation"
RequestExecutionLevel user
AllowSkipFiles off
ShowInstDetails nevershow
ShowUninstDetails nevershow
BrandingText "Tilik ${VERSI}"
VIProductVersion "${VERSI}.0"
VIAddVersionKey ProductName "Tilik"
VIAddVersionKey ProductVersion "${VERSI}"
VIAddVersionKey FileVersion "${VERSI}"
VIAddVersionKey FileDescription "Tilik Setup"
VIAddVersionKey LegalCopyright "MIT OR Apache-2.0"

Var Sisihkan ; "ya" kalau hanya mengeluarkan Tilik.exe
Var Data     ; "ya" kalau datanya ikut dihapus
Var Kotak

; Halaman

!define MUI_ICON "${AKAR}/assets/tilik.ico"
!define MUI_UNICON "${AKAR}/assets/tilik.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${SINI}/side.bmp"
!define MUI_CUSTOMFUNCTION_GUIINIT Gambar

!define MUI_WELCOMEPAGE_TITLE "Install Tilik ${VERSI}"
!define MUI_WELCOMEPAGE_TEXT "Look into your data, build dashboards and make slides, all on this computer.$\r$\n$\r$\nTilik is installed for your account only, so it does not need an administrator.$\r$\n$\r$\nIf Tilik is already installed, this version takes its place and your data stays as it is."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Tilik is installed"
!define MUI_FINISHPAGE_TEXT "You can find it in the Start menu. New versions come by themselves, and you can change that in Settings."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Tilik.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Tilik"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Add an icon to the desktop"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION Desktop
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.Tanya un.Dijawab
!define MUI_PAGE_HEADER_TEXT "Remove Tilik"
!define MUI_PAGE_HEADER_SUBTEXT "Tilik is being removed."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Tilik is removed"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "You can close this window."
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Pasang

; Program yang sedang berjalan tidak bisa ditulisi, jadi Tilik harus ditutup dulu.
!macro Tertutup un
Function ${un}Tertutup
  ${DoWhile} ${FileExists} "$INSTDIR\Tilik.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\Tilik.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Tilik is open. Close its window, then choose Retry." /SD IDCANCEL IDRETRY lagi
    SetErrorLevel 3
    Quit
    lagi:
  ${Loop}
FunctionEnd
!macroend
!insertmacro Tertutup ""
!insertmacro Tertutup "un."

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/STAGE" $1
  ${IfNot} ${Errors}
    StrCpy $Sisihkan "ya"
    Return
  ${EndIf}
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Tilik needs 64-bit Windows 10 or 11." /SD IDOK
    SetErrorLevel 4
    Quit
  ${EndIf}
FunctionEnd

; Di layar yang rapat, gambarnya diganti yang dua kali lebih besar.
Function Gambar
  System::Call "user32::GetDC(p 0) p .r0"
  System::Call "gdi32::GetDeviceCaps(p r0, i 88) i .r1"
  System::Call "user32::ReleaseDC(p 0, p r0)"
  ${If} $1 > 96
    InitPluginsDir
    File "/oname=$PLUGINSDIR\modern-wizard.bmp" "${SINI}/side-large.bmp"
  ${EndIf}
FunctionEnd

Function Desktop
  CreateShortcut "$DESKTOP\Tilik.lnk" "$INSTDIR\Tilik.exe"
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  ${If} $Sisihkan == "ya"
    File "/oname=Tilik.exe" "${PROGRAM}"
    Return
  ${EndIf}
  Call Tertutup
  File "/oname=Tilik.exe" "${PROGRAM}"
  File "/oname=LICENSE-MIT.txt" "${AKAR}/LICENSE-MIT"
  File "/oname=LICENSE-APACHE.txt" "${AKAR}/LICENSE-APACHE"
  File "${AKAR}/THIRD-PARTY-LICENSES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Tilik.lnk" "$INSTDIR\Tilik.exe"

  ; Tautan tilik:// dari halaman Edit together. Yang sudah terpasang sebelumnya didaftarkan Tilik sendiri, lihat src/update.rs
  WriteRegStr HKCU "${TAUTAN}" "" "URL:Tilik"
  WriteRegStr HKCU "${TAUTAN}" "URL Protocol" ""
  WriteRegStr HKCU "${TAUTAN}\shell\open\command" "" '"$INSTDIR\Tilik.exe" "%1"'

  ; DisplayVersion juga diganti Tilik sendiri setelah memperbarui dirinya.
  WriteRegStr HKCU "${DAFTAR}" "DisplayName" "Tilik"
  WriteRegStr HKCU "${DAFTAR}" "DisplayVersion" "${VERSI}"
  WriteRegStr HKCU "${DAFTAR}" "DisplayIcon" "$INSTDIR\Tilik.exe"
  WriteRegStr HKCU "${DAFTAR}" "Publisher" "Tilik"
  WriteRegStr HKCU "${DAFTAR}" "URLInfoAbout" "${SITUS}"
  WriteRegStr HKCU "${DAFTAR}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${DAFTAR}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${DAFTAR}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${DAFTAR}" "NoModify" 1
  WriteRegDWORD HKCU "${DAFTAR}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K /G=0" $0 $1 $2
  WriteRegDWORD HKCU "${DAFTAR}" "EstimatedSize" $0
SectionEnd

; Hapus

; Datanya hanya ikut dihapus kalau diminta di sini. Dengan /S selalu dibiarkan.
Function un.Tanya
  !insertmacro MUI_HEADER_TEXT "Remove Tilik" "Tilik will be removed from this computer."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 36u "Your peeks, dashboards, slides, uploaded files and saved connections stay on this computer, so they are there again if you install Tilik later."
  Pop $0
  ${NSD_CreateCheckbox} 0 44u 100% 12u "Delete all of that too. This can't be undone."
  Pop $Kotak
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Remove"
  nsDialogs::Show
FunctionEnd
Function un.Dijawab
  ${NSD_GetState} $Kotak $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $Data "ya"
  ${EndIf}
FunctionEnd

Section Uninstall
  Call un.Tertutup
  Delete "$INSTDIR\Tilik.exe"
  Delete "$INSTDIR\Tilik.exe.old"
  Delete "$INSTDIR\Tilik.exe.new"
  Delete "$INSTDIR\LICENSE-MIT.txt"
  Delete "$INSTDIR\LICENSE-APACHE.txt"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  ; Hanya terhapus kalau sudah kosong.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Tilik.lnk"
  Delete "$DESKTOP\Tilik.lnk"
  DeleteRegKey HKCU "${DAFTAR}"
  DeleteRegKey HKCU "${TAUTAN}"
  ; Ukuran jendela untuk slide di komputer lain.
  RMDir /r "$LOCALAPPDATA\Tilik\cache"
  ; Versi baru yang belum sempat dipasang.
  RMDir /r "$LOCALAPPDATA\Tilik\data\update"
  ${If} $Data == "ya"
    RMDir /r "$LOCALAPPDATA\Tilik\data"
    RMDir "$LOCALAPPDATA\Tilik"
  ${EndIf}
SectionEnd
