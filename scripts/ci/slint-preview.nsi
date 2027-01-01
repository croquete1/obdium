Unicode true
Name "OBDium Slint Preview"
OutFile "preview-setup.exe"
RequestExecutionLevel user
; NSIS substitutes InstallDir before .onInit when /D points to a file.
; Only the interactive directory picker may supply a default destination.
InstallDir ""
Function .onInit
  StrCmp $INSTDIR "" 0 ready
  IfSilent refuse
  StrCpy $INSTDIR "$LOCALAPPDATA\OBDium Slint Preview"
  Goto ready
refuse:
  SetErrorLevel 2
  Abort
ready:
FunctionEnd
LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Portuguese.nlf"
LangString FolderOccupied 1033 "Choose an empty folder to preserve existing files."
LangString FolderOccupied 2070 "Escolha uma pasta vazia para preservar os ficheiros existentes."
Page directory
Page instfiles
Section
  ; Establish the directory before enumerating it. A file at the requested
  ; path or an unreadable directory must never fall through to extraction.
  ClearErrors
  SetOutPath "$INSTDIR"
  IfErrors occupied
  FindFirst $0 $1 "$INSTDIR\*.*"
  IfErrors occupied
next_entry:
  StrCmp $1 "." advance
  StrCmp $1 ".." advance
  FindClose $0
  Goto occupied
advance:
  FindNext $0 $1
  IfErrors empty_directory next_entry
empty_directory:
  FindClose $0
  ClearErrors
  SetOverwrite off
  File "payload\obdium-slint-preview.exe"
  File "payload\LICENSE"
  SetOutPath "$INSTDIR\data"
  File "payload\data\code-descriptions.sqlite"
  File "payload\data\model-pids.sqlite"
  File "payload\data\requests.json"
  File "payload\data\vpic.sqlite.xz"
  Goto done
occupied:
  MessageBox MB_OK|MB_ICONSTOP "$(FolderOccupied)" /SD IDOK
  SetErrorLevel 2
  Abort
done:
SectionEnd
