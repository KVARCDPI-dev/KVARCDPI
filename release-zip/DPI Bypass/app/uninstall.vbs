Set sh = CreateObject("Shell.Application")
Set fso = CreateObject("Scripting.FileSystemObject")
script = fso.GetParentFolderName(WScript.ScriptFullName) & "\Uninstall.ps1"
sh.ShellExecute "powershell.exe", "-NoProfile -ExecutionPolicy Bypass -File """ & script & """", "", "runas", 0
