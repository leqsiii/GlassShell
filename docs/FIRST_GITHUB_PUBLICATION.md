# How to Publish GlassShell on GitHub for the First Time / Перша публікація на GitHub

Target Repository: `https://github.com/leqsiii/GlassShell`

---

## Українська інструкція (покроково для власника)

### 1. Встановіть Git на Windows (якщо ще не встановлений)
Завантажте Git for Windows з https://git-scm.com/download/win або встановіть через `winget`:
```powershell
winget install --id Git.Git -e --source winget
```
Перезапустіть термінал і перевірте:
```powershell
git --version
git config --global user.name "leqsiii"
git config --global user.email "<ваша-пошта-github>"
```

### 2. Створіть репозиторій на GitHub
1. Відкрийте https://github.com/new
2. **Owner**: `leqsiii`
3. **Repository name**: `GlassShell`
4. Оберіть видимість: **Public** (щоб автооновлення працювали без токенів для всіх користувачів) або **Private** (поки тестуєте).
5. **НЕ створюйте** README, `.gitignore` чи `LICENSE` на веб-сторінці — вони вже підготовлені в локальній папці проєкту.

### 3. Ініціалізуйте локальний Git та зробіть перший коміт
У кореневій папці проєкту (`<project-root>`):
```powershell
git init -b main
git status
```
Переконайтесь, що `target/`, `dist/`, `Data/`, `Updates/`, `*.log`, `*.pfx` **НЕ потрапляють** у `git status` (вони захищені через `.gitignore`).

Додайте файли та створіть перший коміт:
```powershell
git add .
git commit -m "chore: GlassShell v1.0.0 portable-first overhaul"
```

### 4. Підключіть remote та запуште код
```powershell
git remote add origin https://github.com/leqsiii/GlassShell.git
git push -u origin main
```

### 5. Перевірте GitHub Actions CI
1. Перейдіть на вкладку **Actions** у репозиторії `leqsiii/GlassShell`.
2. Переконайтеся, що workflow **CI** пройшов успішно (`cargo test --workspace`, `scripts/build-portable.ps1`, smoke-тест).

### 6. (Опціонально) Секрети для Code Signing
Зараз білди **непідписані** (`unsigned`). Якщо в майбутньому отримаєте Authenticode сертифікат (`.pfx`):
- Settings → Secrets and variables → Actions → додайте:
  - `WINDOWS_SIGN_CERT_PFX` (Base64-рядок `.pfx` файлу)
  - `WINDOWS_SIGN_CERT_PASSWORD` (пароль сертифіката)
Workflow `release.yml` автоматично підпише `glass_shell.exe` перед пакуванням ZIP.

### 7. Опублікуйте перший реліз `v1.0.0`
```powershell
git tag v1.0.0
git push origin v1.0.0
```
GitHub Actions автоматично:
- Перевірить відповідність тегу `v1.0.0` версії в `Cargo.toml` (`1.0.0`).
- Прожене всі тести.
- Збере `GlassShell-v1.0.0-Windows-x64-Portable.zip` та `SHA256SUMS.txt`.
- Створить GitHub Release із цими файлами.

### 8. Перевірте автооновлення
1. Завантажте `GlassShell-v1.0.0-Windows-x64-Portable.zip` зі сторінки Releases на інший ПК або чисту папку.
2. Розпакуйте та запустіть `glass_shell.exe`.
3. Відкрийте **Settings → Updates & About → Check for Updates** — програма звернеться до `https://api.github.com/repos/leqsiii/GlassShell/releases` і покаже статус версії.

---

## English Quick Summary
1. Install Git (`winget install --id Git.Git -e`) and configure `user.name` / `user.email`.
2. Create empty repository `leqsiii/GlassShell` on GitHub (do not initialize with README/LICENSE).
3. Run `git init -b main`, `git add .`, `git commit -m "chore: GlassShell v1.0.0"`, `git remote add origin https://github.com/leqsiii/GlassShell.git`, `git push -u origin main`.
4. Verify `.github/workflows/ci.yml` passes on GitHub Actions.
5. Tag and push `git tag v1.0.0` and `git push origin v1.0.0` to trigger `.github/workflows/release.yml`.
