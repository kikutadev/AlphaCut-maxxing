# Flect integration

The patch targets [Flect 9caf61b](https://github.com/Ko7ayuki/Flect/tree/9caf61b33995360e9e7b790532f7ddd7ca408bbb) and adds an optional BEN3 runtime for its AI background removal action. Flect still owns the Explorer command, progress, cancellation, and output names. AlphaCut-maxxing reads Flect's JSON manifest, runs the batch in one session, and returns the per-file status as JSON lines.

From the pinned Flect checkout:

```powershell
git apply --check 'C:\path\to\AlphaCut-maxxing\integrations\flect\ben3-backend.patch'
git apply 'C:\path\to\AlphaCut-maxxing\integrations\flect\ben3-backend.patch'
$env:FLECT_BEN3_EXE = 'C:\Apps\AlphaCut-maxxing\alphacut.exe'
```

The `$env:FLECT_BEN3_EXE` assignment above only applies to the current PowerShell session, so it reaches Flect only when Flect is started from that same session. To make the variable visible to every process, including Flect launched from Windows Explorer, set it once at the user scope:

```powershell
[Environment]::SetEnvironmentVariable('FLECT_BEN3_EXE', 'C:\Apps\AlphaCut-maxxing\alphacut.exe', 'User')
```

A user-scoped variable is picked up only by processes started after it is set, so restart Explorer or sign out and back in afterwards. Build Flect using its project instructions, then run the patched version with this environment variable available to the process. Configure Flect's AI background removal mode. Choose its AI-only mode to surface BEN3 errors. Flect's own chroma-key mode remains available through its UI.

The integration patch carries Flect's [Apache 2.0 license](../../licenses/Flect-Apache-2.0.txt). AlphaCut-maxxing's standalone Explorer menu is included in the desktop app and works without Flect installed.
