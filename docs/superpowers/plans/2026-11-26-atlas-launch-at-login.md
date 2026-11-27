# Atlas launch at login

Add a PowerShell script beside the release build script. With no arguments it
reports the current user's Atlas Startup shortcut. `Enable` creates the shortcut
to the root `atlas.exe` with the repository as its working directory. The usual
launch path opens the Atlas window. `Disable` removes the shortcut for this
checkout. Preserve a shortcut targeting another executable.

From the Atlas root, use these commands to check, enable, or disable the shortcut.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\launch-at-login.ps1
powershell -ExecutionPolicy Bypass -File scripts\launch-at-login.ps1 Enable
powershell -ExecutionPolicy Bypass -File scripts\launch-at-login.ps1 Disable
```

Build the root executable before enabling. To move Atlas, disable the shortcut
before moving the directory and enable it again from the new location. Windows
also lets you manage startup apps in Settings. The script reports the shortcut
on disk.

Verify the switch actions in a temporary Startup directory. Inspect the saved
shortcut's target, working directory, and arguments. Check repeated commands,
a missing executable, and an existing shortcut for another checkout.

Windows references  [Startup folder](https://learn.microsoft.com/en-us/dotnet/api/system.environment.specialfolder) ·
[Create a shortcut with Windows Script Host](https://learn.microsoft.com/en-us/troubleshoot/windows-client/admin-development/create-desktop-shortcut-with-wsh)
