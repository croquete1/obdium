Unicode true
Name "OBDium Slint Preview"
OutFile "preview-setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\OBDium Slint Preview"
Page directory
Page instfiles
Section
  IfFileExists "$INSTDIR\*.*" occupied
  SetOverwrite off
  SetOutPath "$INSTDIR"
  File "payload\obdium-slint-preview.exe"
  File "payload\LICENSE"
  SetOutPath "$INSTDIR\data"
  File "payload\data\code-descriptions.sqlite"
  File "payload\data\model-pids.sqlite"
  File "payload\data\requests.json"
  File "payload\data\vpic.sqlite.xz"
  Goto done
occupied:
  SetErrorLevel 2
  Abort
done:
SectionEnd
