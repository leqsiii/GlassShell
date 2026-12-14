# Backup, Restore & Safe Cleanup

## Portable Backups (`Backup & Restore` Tab)

- **Format**: Standard ZIP archive (Store method 0 + CRC-32) containing `manifest.toml` (app version, schema version, timestamp, settings CRC-32) and `settings.toml` (with portable path tokens).
- **Restore Scopes**: Restore `All`, `Appearance`, `Dock/Bar`, or `Performance/Tools`. Current settings are automatically backed up to `Data/Backups/` before any restore.
- **Retention**: Configurable retention limit (`3..30`, default `10`) prevents unbounded backup growth.

## System Footprint & Safe Cleanup (`System Footprint` Tab)

- `Data/Config/manifest.toml` tracks every GlassShell-owned folder, file, and verified opt-in registry entry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell`, `HKCU\Software\GlassShell`).
- **Granular Cleanup**: Clear `Data/Cache`, `Data/Logs`, or `Updates` independently without losing your settings.
- **Safe Uninstall**:
  - Restores Windows Taskbar & original desktop `WorkArea` (respecting auto-hide taskbar state).
  - Verifies `HKCU\...\Run\GlassShell` points to `glass_shell.exe` before removal.
  - Exports a `.reg` backup (`GlassShell-registry-backup.reg`) **outside** any `Data/` folder scheduled for deletion so the registry backup survives complete cleanup.
  - Deletes locked files cleanly on a best-effort basis without aborting remaining cleanup steps.
  - Never scans or deletes arbitrary Windows or third-party registry keys.
