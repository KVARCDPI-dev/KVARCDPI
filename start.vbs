Set sh = CreateObject("Wscript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
exe = fso.GetParentFolderName(WScript.ScriptFullName) & "\target\release\kvarcdpi.exe"
sh.Run """" & exe & """", 0, False
