//! Complete 25-language translation catalog for GlassShell UI & Settings Center.
//!
//! Each entry provides native translations for:
//! En, Uk, Ru, Ar, Bg, ZhCn, ZhTw, Cs, Nl, Fr, De, El, Hu, It, Ja, Ko, Pl, PtBr, Pt, Sk, Es, Sv, Th, Tr, Vi.

use crate::i18n::UiLang;

pub fn translate(lang: UiLang, key: &str) -> Option<&'static str> {
    let idx = match lang {
        UiLang::En => 0,
        UiLang::Uk => 1,
        UiLang::Ru => 2,
        UiLang::Ar => 3,
        UiLang::Bg => 4,
        UiLang::ZhCn => 5,
        UiLang::ZhTw => 6,
        UiLang::Cs => 7,
        UiLang::Nl => 8,
        UiLang::Fr => 9,
        UiLang::De => 10,
        UiLang::El => 11,
        UiLang::Hu => 12,
        UiLang::It => 13,
        UiLang::Ja => 14,
        UiLang::Ko => 15,
        UiLang::Pl => 16,
        UiLang::PtBr => 17,
        UiLang::Pt => 18,
        UiLang::Sk => 19,
        UiLang::Es => 20,
        UiLang::Sv => 21,
        UiLang::Th => 22,
        UiLang::Tr => 23,
        UiLang::Vi => 24,
    };

    for &(k, vals) in CATALOG {
        if k == key {
            return Some(vals[idx]);
        }
    }
    for &(k, vals) in crate::i18n_catalog_extra::EXTRA_CATALOG {
        if k == key {
            return Some(vals[idx]);
        }
    }
    for &(k, vals) in crate::i18n_catalog_startmenu::STARTMENU_CATALOG {
        if k == key {
            return Some(vals[idx]);
        }
    }
    None
}

pub fn catalog_keys() -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = CATALOG.iter().map(|&(k, _)| k).collect();
    keys.extend(
        crate::i18n_catalog_extra::EXTRA_CATALOG
            .iter()
            .map(|&(k, _)| k),
    );
    keys.extend(
        crate::i18n_catalog_startmenu::STARTMENU_CATALOG
            .iter()
            .map(|&(k, _)| k),
    );
    keys
}

type Entry = (&'static str, [&'static str; 25]);

// Order per entry:
// [En, Uk, Ru, Ar, Bg, ZhCn, ZhTw, Cs, Nl, Fr, De, El, Hu, It, Ja, Ko, Pl, PtBr, Pt, Sk, Es, Sv, Th, Tr, Vi]
const CATALOG: &[Entry] = &[
    (
        "settings.title",
        [
            "Settings", "Налаштування", "Настройки", "الإعدادات", "Настройки", "设置", "設定",
            "Nastavení", "Instellingen", "Paramètres", "Einstellungen", "Ρυθμίσεις", "Beállítások",
            "Impostazioni", "設定", "설정", "Ustawienia", "Configurações", "Definições",
            "Nastavenia", "Configuración", "Inställningar", "การตั้งค่า", "Ayarlar", "Cài đặt",
        ],
    ),
    (
        "settings.search_placeholder",
        [
            "Search settings…", "Пошук налаштувань…", "Поиск настроек…", "ابحث في الإعدادات…",
            "Търсене в настройките…", "搜索设置…", "搜尋設定…", "Hledat v nastavení…",
            "Instellingen zoeken…", "Rechercher…", "Einstellungen suchen…", "Αναζήτηση ρυθμίσεων…",
            "Beállítások keresése…", "Cerca impostazioni…", "設定を検索…", "설정 검색…",
            "Szukaj ustawień…", "Pesquisar configurações…", "Pesquisar definições…",
            "Hľadať v nastaveniach…", "Buscar configuración…", "Sök inställningar…",
            "ค้นหาการตั้งค่า…", "Ayarlarda ara…", "Tìm kiếm cài đặt…",
        ],
    ),
    (
        "settings.search_results",
        [
            "Search Results", "Результати пошуку", "Результаты поиска", "نتائج البحث",
            "Резултати от търсенето", "搜索结果", "搜尋結果", "Výsledky hledání",
            "Zoekresultaten", "Résultats de recherche", "Suchergebnisse", "Αποτελέσματα αναζήτησης",
            "Keresési eredmények", "Risultati di ricerca", "検索結果", "검색 결과",
            "Wyniki wyszukiwania", "Resultados da pesquisa", "Resultados da pesquisa",
            "Výsledky hľadania", "Resultados de búsqueda", "Sökresultat",
            "ผลการค้นหา", "Arama Sonuçları", "Kết quả tìm kiếm",
        ],
    ),
    (
        "settings.no_results",
        [
            "No matching settings found.", "Відповідних налаштувань не знайдено.", "Подходящих настроек не найдено.",
            "لم يتم العثور على إعدادات مطابقة.", "Няма намерени съвпадащи настройки.",
            "未找到匹配的设置。", "找不到相符的設定。", "Nenalezena žádná odpovídající nastavení.",
            "Geen overeenkomende instellingen gevonden.", "Aucun paramètre correspondant trouvé.",
            "Keine passenden Einstellungen gefunden.", "Δεν βρέθηκαν αντίστοιχες ρυθμίσεις.",
            "Nem található egyező beállítás.", "Nessuna impostazione corrispondente.",
            "一致する設定が見つかりません。", "일치하는 설정을 찾을 수 없습니다.",
            "Nie znaleziono pasujących ustawień.", "Nenhuma configuração correspondente encontrada.",
            "Nenhuma definição correspondente encontrada.", "Nenašli sa žiadne zodpovedajúce nastavenia.",
            "No se encontraron ajustes coincidentes.", "Inga matchande inställningar hittades.",
            "ไม่พบการตั้งค่าที่ตรงกัน", "Eşleşen ayar bulunamadı.", "Không tìm thấy cài đặt phù hợp.",
        ],
    ),
    (
        "settings.footer_default",
        [
            "Changes save automatically · Scroll with mouse wheel · Esc to close",
            "Зміни зберігаються автоматично · Коліщатко — прокрутка · Esc — закрити",
            "Изменения сохраняются автоматически · Колёсико — прокрутка · Esc — закрыть",
            "تُحفظ التغييرات تلقائياً · Esc للإغلاق",
            "Промените се запазват автоматично · Esc за затваряне",
            "更改会自动保存 · 滚轮滚动 · 按 Esc 关闭",
            "變更會自動儲存 · 滾輪捲動 · 按 Esc 關閉",
            "Změny se ukládají automaticky · Esc pro zavření",
            "Wijzigingen worden automatisch opgeslagen · Esc om te sluiten",
            "Modifications enregistrées automatiquement · Échap pour fermer",
            "Änderungen werden automatisch gespeichert · Esc zum Schließen",
            "Οι αλλαγές αποθηκεύονται αυτόματα · Esc για κλείσιμο",
            "A módosítások automatikusan mentődnek · Esc a bezáráshoz",
            "Modifiche salvate automaticamente · Esc per chiudere",
            "変更は自動保存されます · Escで閉じる",
            "변경 사항이 자동으로 저장됩니다 · Esc로 닫기",
            "Zmiany zapisują się automatycznie · Esc zamyka okno",
            "Alterações salvas automaticamente · Esc para fechar",
            "Alterações guardadas automaticamente · Esc para fechar",
            "Zmeny sa ukladajú automaticky · Esc na zatvorenie",
            "Los cambios se guardan automáticamente · Esc para cerrar",
            "Ändringar sparas automatiskt · Esc för att stänga",
            "บันทึกอัตโนมัติ · กด Esc เพื่อปิด",
            "Değişiklikler otomatik kaydedilir · Kapatmak için Esc",
            "Thay đổi tự động lưu · Nhấn Esc để đóng",
        ],
    ),
    (
        "tab.general",
        [
            "General", "Загальні", "Общие", "عام", "Общи", "常规", "一般",
            "Obecné", "Algemeen", "Général", "Allgemein", "Γενικά", "Általános",
            "Generale", "一般", "일반", "Ogólne", "Geral", "Geral",
            "Všeobecné", "General", "Allmänt", "ทั่วไป", "Genel", "Chung",
        ],
    ),
    (
        "tab.dock",
        [
            "Dock", "Dock", "Dock", "شريط Dock", "Dock", "程序坞", "Dock",
            "Dock", "Dock", "Dock", "Dock", "Dock", "Dock",
            "Dock", "Dock", "Dock", "Dock", "Dock", "Dock",
            "Dock", "Dock", "Dock", "Dock", "Dock", "Dock",
        ],
    ),
    (
        "tab.previews",
        [
            "Previews", "Прев'ю вікон", "Превью окон", "المعاينات", "Прегледи", "窗口预览", "視窗預覽",
            "Náhledy", "Voorbeelden", "Aperçus", "Vorschau", "Προεπισκοπήσεις", "Előnézetek",
            "Anteprime", "プレビュー", "미리 보기", "Podglądy", "Pré-visualizações", "Pré-visualizações",
            "Náhľady", "Vistas previas", "Förhandsvisning", "ตัวอย่างหน้าต่าง", "Önizlemeler", "Xem trước",
        ],
    ),
    (
        "tab.topbar",
        [
            "Top Bar", "Верхня панель", "Верхняя панель", "الشريط العلوي", "Горна лента", "顶部栏", "頂部列",
            "Horní lišta", "Bovenbalk", "Barre supérieure", "Obere Leiste", "Άνω μπάρα", "Felső sáv",
            "Barra superiore", "トップバー", "상단 바", "Górny pasek", "Barra Superior", "Barra Superior",
            "Horná lišta", "Barra superior", "Topplist", "แถบด้านบน", "Üst Çubuk", "Thanh trên",
        ],
    ),
    (
        "tab.appearance",
        [
            "Appearance", "Вигляд", "Внешний вид", "المظهر", "Външен вид", "外观", "外觀",
            "Vzhled", "Uiterlijk", "Apparence", "Darstellung", "Εμφάνιση", "Megjelenés",
            "Aspetto", "外観", "모양", "Wygląd", "Aparência", "Aspeto",
            "Vzhľad", "Apariencia", "Utseende", "รูปลักษณ์", "Görünüm", "Giao diện",
        ],
    ),
    (
        "tab.animations",
        [
            "Animations", "Анімації", "Анимации", "الحركات", "Анимации", "动画", "動畫",
            "Animace", "Animaties", "Animations", "Animationen", "Κινήσεις", "Animációk",
            "Animazioni", "アニメーション", "애니메이션", "Animacje", "Animações", "Animações",
            "Animácie", "Animaciones", "Animeringar", "แอนิเมชัน", "Animasyonlar", "Hiệu ứng",
        ],
    ),
    (
        "tab.performance",
        [
            "Performance", "Продуктивність", "Производительность", "الأداء", "Производителност", "性能", "效能",
            "Výkon", "Prestaties", "Performances", "Leistung", "Επιδόσεις", "Teljesítmény",
            "Prestazioni", "パフォーマンス", "성능", "Wydajność", "Desempenho", "Desempenho",
            "Výkon", "Rendimiento", "Prestanda", "ประสิทธิภาพ", "Performans", "Hiệu năng",
        ],
    ),
    (
        "tab.battery",
        [
            "Battery & Power", "Батарея та живлення", "Батарея и питание", "البطارية والطاقة",
            "Батерия и захранване", "电池与电源", "電池與電源", "Baterie a napájení",
            "Batterij & energie", "Batterie et alimentation", "Akku & Energie", "Μπαταρία & ενέργεια",
            "Akkumulátor", "Batteria e energia", "バッテリーと電源", "배터리 및 전원",
            "Bateria i zasilanie", "Bateria e Energia", "Bateria e Energia",
            "Batéria a napájanie", "Batería y energía", "Batteri och ström",
            "แบตเตอรี่และพลังงาน", "Pil ve Güç", "Pin & Nguồn",
        ],
    ),
    (
        "tab.powertools",
        [
            "PowerTools", "PowerTools", "PowerTools", "أدوات PowerTools", "PowerTools",
            "PowerTools", "PowerTools", "PowerTools", "PowerTools", "PowerTools",
            "PowerTools", "PowerTools", "PowerTools", "PowerTools", "PowerTools",
            "PowerTools", "PowerTools", "PowerTools", "PowerTools", "PowerTools",
            "PowerTools", "PowerTools", "PowerTools", "PowerTools", "PowerTools",
        ],
    ),
    (
        "tab.notifications",
        [
            "Notifications", "Сповіщення", "Уведомления", "الإشعارات",
            "Известия", "通知", "通知", "Oznámení",
            "Meldingen", "Notifications", "Mitteilungen", "Ειδοποιήσεις",
            "Értesítések", "Notifiche", "通知", "알림",
            "Powiadomienia", "Notificações", "Notificações", "Oznámenia",
            "Notificaciones", "Notiser", "การแจ้งเตือน", "Bildirimler",
            "Thông báo",
        ],
    ),
    (
        "tab.backup",
        [
            "Backup & Restore", "Резервні копії", "Резервные копии", "النسخ الاحتياطي",
            "Архивиране", "备份与恢复", "備份與還原", "Záloha a obnovení",
            "Back-up & herstel", "Sauvegarde", "Datensicherung", "Αντίγραφα ασφαλείας",
            "Biztonsági mentés", "Backup e ripristino", "バックアップと復元", "백업 및 복원",
            "Kopia i przywracanie", "Backup e Restauração", "Cópia e Restauro",
            "Záloha a obnova", "Copia y restauración", "Säkerhetskopiering",
            "สำรองและกู้คืน", "Yedekleme ve Geri Yükleme", "Sao lưu & Khôi phục",
        ],
    ),
    (
        "tab.footprint",
        [
            "Privacy & Data", "Приватність і дані", "Приватность и данные", "الخصوصية والبيانات",
            "Поверителност и данни", "隐私与数据", "隱私與資料", "Soukromí a data",
            "Privacy en gegevens", "Confidentialité et données", "Datenschutz & Daten", "Απόρρητο και δεδομένα",
            "Adatvédelem és adatok", "Privacy e dati", "プライバシーとデータ", "개인정보 및 데이터",
            "Prywatność i dane", "Privacidade e dados", "Privacidade e dados", "Súkromie a údaje",
            "Privacidad y datos", "Integritet och data", "ความเป็นส่วนตัวและข้อมูล", "Gizlilik ve Veriler",
            "Quyền riêng tư và dữ liệu",
        ],
    ),
    (
        "tab.updates",
        [
            "Updates & About", "Про програму", "О программе",
            "التحديثات وحول التطبيق", "Актуализации и Относно", "更新与关于", "更新與關於",
            "Aktualizace a O aplikaci", "Updates & Over", "Mises à jour et À propos",
            "Updates & Über", "Ενημερώσεις & Σχετικά", "Frissítések és Névjegy",
            "Aggiornamenti e Info", "アップデートと情報", "업데이트 및 정보",
            "Aktualizacje i O programie", "Atualizações e Sobre", "Atualizações e Acerca",
            "Aktualizácie a O aplikácii", "Actualizaciones y Acerca", "Uppdateringar & Om",
            "อัปเดตและเกี่ยวกับ", "Güncellemeler ve Hakkında", "Cập nhật & Giới thiệu",
        ],
    ),
    // Common buttons & labels
    (
        "common.language",
        [
            "Interface Language", "Мова інтерфейсу", "Язык интерфейса", "لغة الواجهة",
            "Език на интерфейса", "界面语言", "介面語言", "Jazyk rozhraní",
            "Taal van interface", "Langue de l'interface", "Oberflächensprache", "Γλώσσα διεπαφής",
            "Felület nyelve", "Lingua interfaccia", "表示言語", "인터페이스 언어",
            "Język interfejsu", "Idioma da Interface", "Idioma da Interface",
            "Jazyk rozhrania", "Idioma de interfaz", "Gränssnittsspråk",
            "ภาษาของโปรแกรม", "Arayüz Dili", "Ngôn ngữ giao diện",
        ],
    ),
    (
        "common.auto_os",
        [
            "Auto (OS Language)", "Авто (мова ОС)", "Авто (язык ОС)", "تلقائي (لغة النظام)",
            "Авто (език на ОС)", "自动（跟随系统）", "自動（跟隨系統）", "Automaticky (jazyk OS)",
            "Automatisch (OS-taal)", "Auto (langue du système)", "Automatisch (OS-Sprache)",
            "Αυτόματο (γλώσσα OS)", "Automatikus (OS nyelve)", "Automatico (lingua OS)",
            "自動 (OS言語)", "자동 (OS 언어)", "Auto (język systemu)", "Automático (idioma do SO)",
            "Automático (idioma do SO)", "Automaticky (jazyk OS)", "Automático (idioma del SO)",
            "Automatiskt (OS-språk)", "อัตโนมัติ (ภาษาของระบบ)", "Otomatik (Sistem Dili)",
            "Tự động (ngôn ngữ hệ thống)",
        ],
    ),
    (
        "common.autostart",
        [
            "Start with Windows", "Запускати разом із Windows", "Автозапуск с Windows",
            "التشغيل مع Windows", "Стартиране с Windows", "随 Windows 启动", "隨 Windows 啟動",
            "Spustit s Windows", "Starten met Windows", "Démarrer avec Windows", "Mit Windows starten",
            "Εκκίνηση με τα Windows", "Indítás a Windows-zal", "Avvia con Windows",
            "Windows起動時に開始", "Windows 시작 시 자동 실행", "Uruchamiaj z Windows",
            "Iniciar com o Windows", "Iniciar com o Windows", "Spustiť s Windowsom",
            "Iniciar con Windows", "Starta med Windows", "เริ่มพร้อม Windows",
            "Windows ile Başlat", "Khởi động cùng Windows",
        ],
    ),
    (
        "common.reset_defaults",
        [
            "Reset All Settings", "Скинути всі налаштування", "Сбросить все настройки", "إعادة ضبط كل الإعدادات",
            "Нулиране на всички настройки", "重置所有设置", "重置所有設定", "Obnovit vše",
            "Alles terugzetten", "Tout réinitialiser", "Alles zurücksetzen", "Επαναφορά όλων",
            "Összes visszaállítása", "Ripristina tutto", "すべてリセット", "모두 재설정",
            "Resetuj wszystko", "Redefinir tudo", "Repor tudo", "Obnoviť všetko",
            "Restablecer todo", "Återställ allt", "รีเซ็ตทั้งหมด", "Tümünü Sıfırla",
            "Đặt lại tất cả",
        ],
    ),
    (
        "theme.system",
        [
            "System", "Системна", "Системная", "النظام", "Системна", "跟随系统", "跟隨系統",
            "Systém", "Systeem", "Système", "System", "Σύστημα", "Rendszer",
            "Sistema", "システム", "시스템", "Systemowy", "Sistema", "Sistema",
            "Systém", "Sistema", "System", "ตามระบบ", "Sistem", "Hệ thống",
        ],
    ),
    (
        "theme.dark",
        [
            "Dark", "Темна", "Тёмная", "داكن", "Тъмна", "深色", "深色",
            "Tmavý", "Donker", "Sombre", "Dunkel", "Σκούρο", "Sötét",
            "Scuro", "ダーク", "다크", "Ciemny", "Escuro", "Escuro",
            "Tmavý", "Oscuro", "Mörkt", "มืด", "Koyu", "Tối",
        ],
    ),
    (
        "theme.light",
        [
            "Light", "Світла", "Светлая", "فاتح", "Светла", "浅色", "淺色",
            "Světlý", "Licht", "Clair", "Hell", "Φωτεινό", "Világos",
            "Chiaro", "ライト", "라이트", "Jasny", "Claro", "Claro",
            "Svetlý", "Claro", "Ljust", "สว่าง", "Açık", "Sáng",
        ],
    ),
    (
        "perf.low",
        [
            "Low Resource", "Економний", "Низкая нагрузка", "موارد منخفضة",
            "Ниско натоварване", "低占用", "低資源", "Úsporný", "Laag verbruik",
            "Économie", "Geringe Last", "Χαμηλοί πόροι", "Alacsony terhelés",
            "Basso consumo", "省リソース", "저사양", "Oszczędny", "Baixo Recurso",
            "Baixo Recurso", "Úsporný", "Bajo consumo", "Låg belastning",
            "ประหยัดทรัพยากร", "Düşük Kaynak", "Tiết kiệm tài nguyên",
        ],
    ),
    (
        "perf.balanced",
        [
            "Balanced", "Збалансований", "Сбалансированный", "متوازن",
            "Балансиран", "平衡", "平衡", "Vyvážený", "Gebalanceerd",
            "Équilibré", "Ausgewogen", "Ισορροπημένο", "Kiegyensúlyozott",
            "Bilanciato", "バランス", "균형", "Zrównoważony", "Equilibrado",
            "Equilibrado", "Vyvážený", "Equilibrado", "Balanserad",
            "สมดุล", "Dengeli", "Cân bằng",
        ],
    ),
    (
        "perf.high",
        [
            "High Quality", "Висока якість", "Высокое качество", "جودة عالية",
            "Високо качество", "高质量", "高品質", "Vysoká kvalita", "Hoge kwaliteit",
            "Haute qualité", "Hohe Qualität", "Υψηλή ποιότητα", "Magas minőség",
            "Alta qualità", "高品質", "고품질", "Wysoka jakość", "Alta Qualidade",
            "Alta Qualidade", "Vysoká kvalita", "Alta calidad", "Hög kvalitet",
            "คุณภาพสูง", "Yüksek Kalite", "Chất lượng cao",
        ],
    ),
    (
        "updates.check_now",
        [
            "Check for Updates", "Перевірити оновлення", "Проверить обновления", "التحقق من التحديثات",
            "Провери за актуализации", "检查更新", "檢查更新", "Zkontrolovat aktualizace",
            "Controleren op updates", "Vérifier les mises à jour", "Nach Updates suchen",
            "Έλεγχος για ενημερώσεις", "Frissítések keresése", "Verifica aggiornamenti",
            "アップデートを確認", "업데이트 확인", "Sprawdź aktualizacje", "Verificar Atualizações",
            "Procurar Atualizações", "Skontrolovať aktualizácie", "Buscar actualizaciones",
            "Sök efter uppdateringar", "ตรวจสอบการอัปเดต", "Güncellemeleri Denetle", "Kiểm tra cập nhật",
        ],
    ),
    (
        "updates.download_install",
        [
            "Download & Install Update", "Завантажити та встановити", "Скачать и установить",
            "تنزيل وتثبيت التحديث", "Изтегли и инсталирай", "下载并安装更新", "下載並安裝更新",
            "Stáhnout a nainstalovat", "Downloaden en installeren", "Télécharger et installer",
            "Herunterladen & installieren", "Λήψη & εγκατάσταση", "Letöltés és telepítés",
            "Scarica e installa", "ダウンロードしてインストール", "다운로드 및 설치",
            "Pobierz i zainstaluj", "Baixar e Instalar", "Transferir e Instalar",
            "Stiahnuť a nainštalovať", "Descargar e instalar", "Ladda ner och installera",
            "ดาวน์โหลดและติดตั้ง", "İndir ve Yükle", "Tải xuống & Cài đặt",
        ],
    ),
    (
        "backup.export_zip",
        [
            "Export All Settings (.zip)", "Експорт усіх налаштувань (.zip)", "Экспорт настроек (.zip)",
            "تصدير الإعدادات (.zip)", "Експорт на настройките (.zip)", "导出全部设置 (.zip)", "匯出全部設定 (.zip)",
            "Exportovat nastavení (.zip)", "Instellingen exporteren (.zip)", "Exporter (.zip)",
            "Einstellungen exportieren (.zip)", "Εξαγωγή ρυθμίσεων (.zip)", "Beállítások exportálása (.zip)",
            "Esporta impostazioni (.zip)", "設定をエクスポート (.zip)", "설정 내보내기 (.zip)",
            "Eksportuj ustawienia (.zip)", "Exportar Configurações (.zip)", "Exportar Definições (.zip)",
            "Exportovať nastavenia (.zip)", "Exportar ajustes (.zip)", "Exportera inställningar (.zip)",
            "ส่งออกการตั้งค่า (.zip)", "Ayarları Dışa Aktar (.zip)", "Xuất cài đặt (.zip)",
        ],
    ),
    (
        "backup.import_zip",
        [
            "Import / Restore Backup", "Імпорт / Відновлення копії", "Импорт / Восстановление",
            "استيراد / استعادة", "Импорт / Възстановяване", "导入 / 恢复备份", "匯入 / 還原備份",
            "Importovat / Obnovit", "Importeren / Herstellen", "Importer / Restaurer",
            "Importieren / Wiederherstellen", "Εισαγωγή / Επαναφορά", "Importálás / Visszaállítás",
            "Importa / Ripristina", "インポート / 復元", "가져오기 / 복원",
            "Importuj / Przywróć", "Importar / Restaurar", "Importar / Restaurar",
            "Importovať / Obnoviť", "Importar / Restaurar", "Importera / Återställ",
            "นำเข้า / กู้คืน", "İçe Aktar / Geri Yükle", "Nhập / Khôi phục",
        ],
    ),
    (
        "cleanup.uninstall_btn",
        [
            "Remove GlassShell…", "Видалити GlassShell…", "Удалить GlassShell…", "إزالة GlassShell…",
            "Премахване на GlassShell…", "移除 GlassShell…", "移除 GlassShell…", "Odebrat GlassShell…",
            "GlassShell verwijderen…", "Supprimer GlassShell…", "GlassShell entfernen…", "Κατάργηση GlassShell…",
            "GlassShell eltávolítása…", "Rimuovi GlassShell…", "GlassShell を削除…", "GlassShell 제거…",
            "Usuń GlassShell…", "Remover o GlassShell…", "Remover o GlassShell…", "Odstrániť GlassShell…",
            "Quitar GlassShell…", "Ta bort GlassShell…", "ลบ GlassShell…", "GlassShell'i Kaldır…",
            "Gỡ GlassShell…",
        ],
    ),
    (
        "cc.title",
        [
            "Control Center", "Пункт керування", "Пункт управления", "مركز التحكم",
            "Контролен център", "控制中心", "控制中心", "Ovládací centrum",
            "Bedieningspaneel", "Centre de contrôle", "Kontrollzentrum", "Κέντρο ελέγχου",
            "Vezérlőközpont", "Centro di controllo", "コントロールセンター", "제어 센터",
            "Centrum sterowania", "Central de Controle", "Central de Controlo",
            "Ovládacie centrum", "Centro de control", "Kontrollcenter",
            "ศูนย์ควบคุม", "Denetim Merkezi", "Trung tâm điều khiển",
        ],
    ),
    (
        "cc.display",
        [
            "Display", "Екран", "Экран", "الشاشة",
            "Дисплей", "显示器", "顯示器", "Displej",
            "Beeldscherm", "Écran", "Anzeige", "Οθόνη",
            "Kijelző", "Schermo", "ディスプレイ", "디스플레이",
            "Ekran", "Tela", "Ecrã",
            "Displej", "Pantalla", "Skärm",
            "จอแสดงผล", "Ekran", "Màn hình",
        ],
    ),
    (
        "cc.brightness",
        [
            "Brightness", "Яскравість", "Яркость", "السطوع",
            "Яркост", "亮度", "亮度", "Jas",
            "Helderheid", "Luminosité", "Helligkeit", "Φωτεινότητα",
            "Fényerő", "Luminosità", "明るさ", "밝기",
            "Jasność", "Brilho", "Brilho",
            "Jas", "Brillo", "Ljusstyrka",
            "ความสว่าง", "Parlaklık", "Độ sáng",
        ],
    ),
    (
        "cc.brightness_unavailable",
        [
            "Brightness N/A", "Яскравість недоступна", "Яркость недоступна", "السطوع غير متاح",
            "Яркостта е недостъпна", "亮度不可用", "亮度無法使用", "Jas nedostupný",
            "Helderheid n.v.t.", "Luminosité indispo", "Helligkeit n. v.", "Φωτεινότητα μη διαθ.",
            "Fényerő nem elérhető", "Luminosità n/d", "明るさ調整不可", "밝기 조절 불가",
            "Jasność niedostępna", "Brilho indisponível", "Brilho indisponível",
            "Jas nedostupný", "Brillo no disponible", "Ljusstyrka ej tillgänglig",
            "ปรับความสว่างไม่ได้", "Parlaklık yok", "Không chỉnh được sáng",
        ],
    ),
    (
        "cc.night_light",
        [
            "Night Light", "Нічне світло", "Ночной свет", "الضوء الليلي",
            "Нощна светлина", "夜间模式", "夜間光線", "Noční osvětlení",
            "Nachtlamp", "Éclairage nocturne", "Nachtmodus", "Νυχτερινός φωτισμός",
            "Éjszakai fény", "Luce notturna", "夜間モード", "야간 모드",
            "Wyświetlanie nocne", "Luz Noturna", "Luz Noturna",
            "Nočné osvetlenie", "Luz nocturna", "Nattläge",
            "แสงกลางคืน", "Gece Işığı", "Ánh sáng ban đêm",
        ],
    ),
    (
        "cc.hdr",
        [
            "HDR", "HDR", "HDR", "HDR",
            "HDR", "HDR", "HDR", "HDR",
            "HDR", "HDR", "HDR", "HDR",
            "HDR", "HDR", "HDR", "HDR",
            "HDR", "HDR", "HDR",
            "HDR", "HDR", "HDR",
            "HDR", "HDR", "HDR",
        ],
    ),
    (
        "cc.hdr_unavailable",
        [
            "HDR N/A", "HDR недоступний", "HDR недоступен", "HDR غير مدعوم",
            "HDR недостъпен", "不支持 HDR", "不支援 HDR", "HDR nedostupné",
            "HDR n.v.t.", "HDR indispo", "HDR nicht verf.", "HDR μη διαθ.",
            "HDR nem elérhető", "HDR non supportato", "HDR非対応", "HDR 미지원",
            "HDR niedostępny", "HDR indisponível", "HDR indisponível",
            "HDR nedostupné", "HDR no disponible", "HDR stöds ej",
            "ไม่รองรับ HDR", "HDR yok", "Không hỗ trợ HDR",
        ],
    ),
    (
        "cc.focus",
        [
            "Focus", "Зосередження", "Фокусировка", "التركيز",
            "Фокус", "专注", "專注", "Soukromí",
            "Focus", "Concentration", "Fokus", "Εστίαση",
            "Fókusz", "Full immersion", "集中モード", "집중",
            "Skupienie", "Foco", "Foco",
            "Sústredenie", "Concentración", "Fokus",
            "โฟกัส", "Odak", "Tập trung",
        ],
    ),
    (
        "cc.projection",
        [
            "Project", "Проєктор", "Проектор", "العرض",
            "Проектиране", "投影", "投影", "Promítat",
            "Projecteren", "Projeter", "Projizieren", "Προβολή",
            "Kivetítés", "Proietta", "画面出力", "프로젝트",
            "Projekcja", "Projetar", "Projetar",
            "Premietať", "Proyectar", "Projicera",
            "ฉายภาพ", "Yansıt", "Trình chiếu",
        ],
    ),
    (
        "cc.hotspot",
        [
            "Hotspot", "Точка доступу", "Точка доступа", "نقطة اتصال",
            "Хотспот", "移动热点", "行動熱點", "Hotspot",
            "Hotspot", "Point d'accès", "Hotspot", "Hotspot",
            "Hotspot", "Hotspot", "ホットスポット", "핫스팟",
            "Hotspot", "Hotspot", "Hotspot",
            "Hotspot", "Zona Wi-Fi", "Hotspot",
            "ฮอตสปอต", "Etkin Nokta", "Điểm phát",
        ],
    ),
    (
        "cc.power_plans",
        [
            "Power Plan", "Живлення", "Питание", "خطة الطاقة",
            "Захранване", "电源计划", "電源計劃", "Napájení",
            "Energiebeheer", "Alimentation", "Energieplan", "Ενέργεια",
            "Energiaterv", "Energia", "電源プラン", "전원 관리",
            "Plan zasilania", "Plano de Energia", "Plano de Energia",
            "Napájanie", "Plan de energía", "Energischema",
            "แผนพลังงาน", "Güç Planı", "Chế độ nguồn",
        ],
    ),
    (
        "cc.theme_dark",
        [
            "Dark Mode", "Темна тема", "Тёмная тема", "الوضع الداكن",
            "Тъмна тема", "深色模式", "深色模式", "Tmavý režim",
            "Donker", "Mode sombre", "Dunkel", "Σκούρο θέμα",
            "Sötét mód", "Modalità scura", "ダーク", "다크 모드",
            "Tryb ciemny", "Modo Escuro", "Modo Escuro",
            "Tmavý režim", "Modo oscuro", "Mörkt läge",
            "โหมดมืด", "Koyu Mod", "Chế độ tối",
        ],
    ),
    (
        "cc.theme_light",
        [
            "Light Mode", "Світла тема", "Светлая тема", "الوضع الفاتح",
            "Светла тема", "浅色模式", "淺色模式", "Světlý režim",
            "Licht", "Mode clair", "Hell", "Φωτεινό θέμα",
            "Világos mód", "Modalità chiara", "ライト", "라이트 모드",
            "Tryb jasny", "Modo Claro", "Modo Claro",
            "Svetlý režim", "Modo claro", "Ljust läge",
            "โหมดสว่าง", "Açık Mod", "Chế độ sáng",
        ],
    ),
    (
        "cc.managed_by_windows",
        [
            "Managed by Windows", "Керується Windows", "Управляется Windows", "يدار بواسطة Windows",
            "Управлява се от Windows", "由 Windows 管理", "由 Windows 管理", "Spravováno Windows",
            "Beheerd door Windows", "Géré par Windows", "Von Windows verwaltet", "Διαχείριση από Windows",
            "A Windows kezeli", "Gestito da Windows", "Windowsで管理", "Windows에서 관리",
            "Zarządzane przez Windows", "Gerido pelo Windows", "Gerido pelo Windows",
            "Spravované Windows", "Gestionado por Windows", "Hanteras av Windows",
            "จัดการโดย Windows", "Windows yönetir", "Do Windows quản lý",
        ],
    ),
    (
        "display.scale",
        [
            "Scale", "Масштаб", "Масштаб", "الحجم",
            "Мащаб", "缩放", "縮放", "Měřítko",
            "Schaal", "Échelle", "Skalierung", "Κλίμακα",
            "Méret", "Scala", "拡大縮小", "배율",
            "Skala", "Escala", "Escala",
            "Mierka", "Escala", "Skala",
            "มาตราส่วน", "Ölçek", "Tỉ lệ",
        ],
    ),
    (
        "display.proj_pc_only",
        [
            "PC screen only", "Лише екран ПК", "Только экран ПК", "شاشة الكمبيوتر فقط",
            "Само екранът на ПК", "仅电脑屏幕", "僅電腦螢幕", "Jen obrazovka PC",
            "Alleen pc-scherm", "Écran PC seul", "Nur PC-Bildschirm", "Μόνο οθόνη Υ/Π",
            "Csak a gép képernyője", "Solo schermo PC", "PC画面のみ", "PC 화면만",
            "Tylko ekran PC", "Somente tela do PC", "Apenas ecrã do PC",
            "Iba obrazovka PC", "Solo pantalla PC", "Endast datorskärm",
            "หน้าจอพีซีเท่านั้น", "Yalnızca PC ekranı", "Chỉ màn hình PC",
        ],
    ),
    (
        "display.proj_duplicate",
        [
            "Duplicate", "Дублювати", "Дублировать", "تكرار",
            "Дублиране", "复制", "同步顯示", "Duplikovat",
            "Dupliceren", "Dupliquer", "Duplizieren", "Διπλότυπο",
            "Megkettőzés", "Duplica", "複製", "복제",
            "Duplikuj", "Duplicar", "Duplicar",
            "Duplikovať", "Duplicar", "Duplicera",
            "ทำซ้ำ", "Yinele", "Nhân bản",
        ],
    ),
    (
        "display.proj_extend",
        [
            "Extend", "Розширити", "Расширить", "توسيع",
            "Разширяване", "扩展", "延伸", "Rozšířit",
            "Uitbreiden", "Étendre", "Erweitern", "Επέκταση",
            "Kiterjesztés", "Estendi", "拡張", "확장",
            "Rozszerz", "Estender", "Estender",
            "Rozšíriť", "Extender", "Utvidga",
            "ขยาย", "Uzat", "Mở rộng",
        ],
    ),
    (
        "display.proj_second_only",
        [
            "Second screen only", "Лише другий екран", "Только второй экран", "الشاشة الثانية فقط",
            "Само втори екран", "仅第二屏幕", "僅第二螢幕", "Jen druhá obrazovka",
            "Alleen tweede scherm", "Deuxième écran", "Nur zweiter Schirm", "Μόνο 2η οθόνη",
            "Csak 2. kijelző", "Solo secondo schermo", "セカンドのみ", "두 번째 화면만",
            "Tylko drugi ekran", "Somente segunda tela", "Apenas 2.º ecrã",
            "Iba druhá obrazovka", "Solo segunda pantalla", "Endast andra skärm",
            "หน้าจอที่สองเท่านั้น", "Yalnızca 2. ekran", "Chỉ màn hình phụ",
        ],
    ),
    (
        "display.settings",
        [
            "Display Settings", "Налаштування екрана", "Параметры экрана", "إعدادات العرض",
            "Настройки на дисплея", "显示设置", "顯示器設定", "Nastavení displeje",
            "Beeldscherminstellingen", "Paramètres d'écran", "Anzeigeeinstellungen", "Ρυθμίσεις οθόνης",
            "Kijelzőbeállítások", "Impostazioni schermo", "ディスプレイ設定", "디스플레이 설정",
            "Ustawienia ekranu", "Config. de Tela", "Definições de Ecrã",
            "Nastavenia displeja", "Config. de pantalla", "Skärminställningar",
            "ตั้งค่าจอแสดงผล", "Ekran Ayarları", "Cài đặt màn hình",
        ],
    ),
    (
        "sound.title",
        [
            "Sound", "Звук", "Звук", "الصوت",
            "Звук", "声音", "音效", "Zvuk",
            "Geluid", "Son", "Ton", "Ήχος",
            "Hang", "Audio", "サウンド", "사운드",
            "Dźwięk", "Som", "Som",
            "Zvuk", "Sonido", "Ljud",
            "เสียง", "Ses", "Âm thanh",
        ],
    ),
    (
        "sound.master",
        [
            "Master Volume", "Загальна гучність", "Общая громкость", "الصوت الرئيسي",
            "Обща сила", "主音量", "主音量", "Hlavní hlasitost",
            "Hoofdvolume", "Volume principal", "Gesamtlautstärke", "Κύρια ένταση",
            "Fő hangerő", "Volume principale", "主音量", "마스터 볼륨",
            "Głośność główna", "Volume Principal", "Volume Principal",
            "Hlavná hlasitosť", "Volumen principal", "Huvudvolym",
            "ระดับเสียงหลัก", "Ana Ses", "Âm lượng chính",
        ],
    ),
    (
        "sound.app_mixer",
        [
            "App Mixer", "Мікшер програм", "Микшер приложений", "مازج التطبيقات",
            "Миксер на приложения", "应用混音器", "應用程式混音器", "Směšovač aplikací",
            "App-mixer", "Mixeur d'apps", "App-Mixer", "Μίκτης εφαρμογών",
            "Alkalmazás-keverő", "Mixer app", "アプリ音量", "앱 믹서",
            "Mikser aplikacji", "Mixer de Apps", "Misturador de Apps",
            "Mixér aplikácií", "Mezclador de apps", "Appmixer",
            "มิกเซอร์แอป", "Uygulama Karıştırıcı", "Trình trộn âm",
        ],
    ),
    (
        "sound.system_sounds",
        [
            "System Sounds", "Системні звуки", "Системные звуки", "أصوات النظام",
            "Системни звуци", "系统声音", "系統音效", "Systémové zvuky",
            "Systeemgeluiden", "Sons système", "Systemklänge", "Ήχοι συστήματος",
            "Rendszerhangok", "Suoni di sistema", "システム音", "시스템 소리",
            "Dźwięki systemu", "Sons do Sistema", "Sons do Sistema",
            "Systémové zvuky", "Sonidos del sistema", "Systemljud",
            "เสียงระบบ", "Sistem Sesleri", "Âm thanh hệ thống",
        ],
    ),
    (
        "sound.no_active_apps",
        [
            "No active apps", "Немає активних програм", "Нет активных приложений", "لا توجد تطبيقات نشطة",
            "Няма активни приложения", "无活动应用", "無使用中的應用程式", "Žádné aktivní aplikace",
            "Geen actieve apps", "Aucune app active", "Keine aktiven Apps", "Καμία ενεργή εφαρμ.",
            "Nincs aktív alkalmazás", "Nessuna app attiva", "再生中のアプリなし", "활성 앱 없음",
            "Brak aktywnych aplikacji", "Nenhum app ativo", "Sem apps ativas",
            "Žiadne aktívne aplikácie", "Sin apps activas", "Inga aktiva appar",
            "ไม่มีแอปที่ใช้งานอยู่", "Etkin uygulama yok", "Không có ứng dụng phát",
        ],
    ),
    (
        "sound.spatial_audio",
        [
            "Spatial Audio", "Просторовий звук", "Пространств. звук", "صوت مكاني",
            "Пространствен звук", "空间音效", "空間音效", "Prostorový zvuk",
            "Ruimtelijk geluid", "Audio spatial", "Raumklang", "Χωρικός ήχος",
            "Térbeli hang", "Audio spaziale", "立体音響", "공간 음향",
            "Dźwięk przestrzenny", "Áudio Espacial", "Áudio Espacial",
            "Priestorový zvuk", "Audio espacial", "Rumsligt ljud",
            "เสียงรอบทิศทาง", "Uzamsal Ses", "Âm thanh không gian",
        ],
    ),
    (
        "sound.spatial_off",
        [
            "Off", "Вимкнено", "Выкл.", "متوقف",
            "Изкл.", "关闭", "關閉", "Vypnuto",
            "Uit", "Désactivé", "Aus", "Ανενεργό",
            "Ki", "Disattivo", "オフ", "끔",
            "Wył.", "Desativado", "Desativado",
            "Vypnuté", "Desactivado", "Av",
            "ปิด", "Kapalı", "Tắt",
        ],
    ),
    (
        "sound.output",
        [
            "Output", "Вивід", "Вывод", "الإخراج",
            "Изход", "输出", "輸出", "Výstup",
            "Uitvoer", "Sortie", "Ausgabe", "Έξοδος",
            "Kimenet", "Uscita", "出力", "출력",
            "Wyjście", "Saída", "Saída",
            "Výstup", "Salida", "Utdata",
            "เอาต์พุต", "Çıkış", "Đầu ra",
        ],
    ),
    (
        "sound.input",
        [
            "Input", "Ввід", "Ввод", "الإدخال",
            "Вход", "输入", "輸入", "Vstup",
            "Invoer", "Entrée", "Eingabe", "Είσοδος",
            "Bemenet", "Ingresso", "入力", "입력",
            "Wejście", "Entrada", "Entrada",
            "Vstup", "Entrada", "Indata",
            "อินพุต", "Giriş", "Đầu vào",
        ],
    ),
    (
        "sound.default_output",
        [
            "Default Output", "Вивід за замовчуванням", "Вывод по умолчанию", "الإخراج الافتراضي",
            "Изход по подразбиране", "默认输出", "預設輸出", "Výchozí výstup",
            "Standaard uitvoer", "Sortie par défaut", "Standardausgabe", "Προεπιλ. έξοδος",
            "Alapért. kimenet", "Uscita predefinita", "既定の出力", "기본 출력",
            "Domyślne wyjście", "Saída Padrão", "Saída Predefinida",
            "Predvolený výstup", "Salida predeterminada", "Standardutdata",
            "เอาต์พุตเริ่มต้น", "Varsayılan Çıkış", "Đầu ra mặc định",
        ],
    ),
    (
        "sound.default_input",
        [
            "Default Input", "Ввід за замовчуванням", "Ввод по умолчанию", "الإدخال الافتراضي",
            "Вход по подразбиране", "默认输入", "預設輸入", "Výchozí vstup",
            "Standaard invoer", "Entrée par défaut", "Standardeingabe", "Προεπιλ. είσοδος",
            "Alapért. bemenet", "Ingresso predefinito", "既定の入力", "기본 입력",
            "Domyślne wejście", "Entrada Padrão", "Entrada Predefinida",
            "Predvolený vstup", "Entrada predeterminada", "Standardindata",
            "อินพุตเริ่มต้น", "Varsayılan Giriş", "Đầu vào mặc định",
        ],
    ),
    (
        "sound.muted",
        [
            "Muted", "Без звуку", "Без звука", "مكتوم",
            "Заглушен", "已静音", "已靜音", "Ztlumeno",
            "Gedempt", "Muet", "Stumm", "Σίγαση",
            "Némítva", "Muto", "ミュート", "음소거됨",
            "Wyciszony", "Sem som", "Sem som",
            "Stlmené", "Silenciado", "Ljud av",
            "ปิดเสียง", "Sessiz", "Đã tắt tiếng",
        ],
    ),
    (
        "sound.settings",
        [
            "Sound Settings", "Налаштування звуку", "Параметры звука", "إعدادات الصوت",
            "Настройки на звука", "声音设置", "音效設定", "Nastavení zvuku",
            "Geluidsinstellingen", "Paramètres audio", "Toneinstellungen", "Ρυθμίσεις ήχου",
            "Hangbeállítások", "Impostazioni audio", "サウンド設定", "사운드 설정",
            "Ustawienia dźwięku", "Config. de Som", "Definições de Som",
            "Nastavenia zvuku", "Config. de sonido", "Ljudinställningar",
            "ตั้งค่าเสียง", "Ses Ayarları", "Cài đặt âm thanh",
        ],
    ),
    (
        "media.title",
        [
            "Now Playing", "Зараз грає", "Сейчас играет", "قيد التشغيل",
            "Сега се изпълнява", "正在播放", "現正播放", "Právě hraje",
            "Nu aan het spelen", "Lecture en cours", "Aktuelle Wiedergabe", "Αναπαραγωγή",
            "Most játszott", "In riproduzione", "再生中", "지금 재생 중",
            "Teraz odtwarzane", "Reproduzindo", "A reproduzir",
            "Práve hrá", "Reproduciendo", "Spelas nu",
            "กำลังเล่น", "Şimdi Çalınıyor", "Đang phát",
        ],
    ),
    (
        "media.not_playing",
        [
            "Not Playing", "Не відтворюється", "Не воспроизводится", "متوقف",
            "Не се възпроизвежда", "未在播放", "未在播放", "Nepřehrává se",
            "Speelt niet", "Aucune lecture", "Keine Wiedergabe", "Δεν αναπαράγεται",
            "Nem játszik", "Non in riproduzione", "停止中", "재생 중 아님",
            "Nie odtwarza", "Não reproduzindo", "Não está a reproduzir",
            "Neprehráva sa", "Sin reproducción", "Spelas inte",
            "ไม่ได้เล่น", "Oynatılmıyor", "Không phát",
        ],
    ),
    (
        "media.live",
        [
            "LIVE", "ЕФІР", "ЭФИР", "مباشر",
            "НА ЖИВО", "直播", "直播", "ŽIVĚ",
            "LIVE", "EN DIRECT", "LIVE", "ΖΩΝΤΑΝΑ",
            "ÉLŐ", "LIVE", "ライブ", "실시간",
            "NA ŻYWO", "AO VIVO", "EM DIRETO",
            "NAŽIVO", "EN VIVO", "LIVE",
            "สด", "CANLI", "TRỰC TIẾP",
        ],
    ),
    (
        "media.shuffle",
        [
            "Shuffle", "Випадково", "Перемешать", "عشوائي",
            "Разбъркано", "随机播放", "隨機播放", "Náhodně",
            "Shuffle", "Aléatoire", "Zufall", "Τυχαία",
            "Keverés", "Casuale", "シャッフル", "셔플",
            "Losowo", "Aleatório", "Aleatório",
            "Náhodne", "Aleatorio", "Blanda",
            "สุ่ม", "Karıştır", "Trộn bài",
        ],
    ),
    (
        "media.repeat",
        [
            "Repeat", "Повтор", "Повтор", "تكرار",
            "Повторение", "循环播放", "重複播放", "Opakovat",
            "Herhalen", "Répéter", "Wiederholen", "Επανάληψη",
            "Ismétlés", "Ripeti", "リピート", "반복",
            "Powtarzaj", "Repetir", "Repetir",
            "Opakovať", "Repetir", "Upprepa",
            "เล่นซ้ำ", "Yinele", "Lặp lại",
        ],
    ),
    (
        "media.no_sessions",
        [
            "No active media", "Немає активного медіа", "Нет активного медиа", "لا توجد وسائط نشطة",
            "Няма активна медия", "无活动媒体", "無使用中媒體", "Žádná aktivní média",
            "Geen actieve media", "Aucun média actif", "Keine aktiven Medien", "Κανένα ενεργό μέσο",
            "Nincs aktív média", "Nessun media attivo", "メディアなし", "활성 미디어 없음",
            "Brak aktywnych mediów", "Nenhuma mídia ativa", "Sem multimédia ativa",
            "Žiadne aktívne médiá", "Sin multimedia activa", "Inga aktiva medier",
            "ไม่มีสื่อที่กำลังเล่น", "Etkin medya yok", "Không có phương tiện",
        ],
    ),
    (
        "common.on",
        [
            "On", "Увімк.", "Вкл.", "تشغيل",
            "Вкл.", "开启", "開啟", "Zap.",
            "Aan", "Activé", "Ein", "Ενεργό",
            "Be", "Attivo", "オン", "켜짐",
            "Wł.", "Ligado", "Ligado",
            "Zap.", "Activado", "På",
            "เปิด", "Açık", "Bật",
        ],
    ),
    (
        "common.off",
        [
            "Off", "Вимк.", "Выкл.", "إيقاف",
            "Изкл.", "关闭", "關閉", "Vyp.",
            "Uit", "Désactivé", "Aus", "Ανενεργό",
            "Ki", "Spento", "オフ", "꺼짐",
            "Wył.", "Desligado", "Desligado",
            "Vyp.", "Desactivado", "Av",
            "ปิด", "Kapalı", "Tắt",
        ],
    ),
    (
        "common.loading",
        [
            "Loading…", "Завантаження…", "Загрузка…", "جارٍ التحميل…",
            "Зареждане…", "加载中…", "載入中…", "Načítání…",
            "Laden…", "Chargement…", "Wird geladen…", "Φόρτωση…",
            "Betöltés…", "Caricamento…", "読み込み中…", "불러오는 중…",
            "Ładowanie…", "Carregando…", "A carregar…",
            "Načítava sa…", "Cargando…", "Laddar…",
            "กำลังโหลด…", "Yükleniyor…", "Đang tải…",
        ],
    ),
    (
        "common.unavailable",
        [
            "Unavailable", "Недоступно", "Недоступно", "غير متاح",
            "Недостъпно", "不可用", "無法使用", "Nedostupné",
            "Niet beschikbaar", "Indisponible", "Nicht verfügbar", "Μη διαθέσιμο",
            "Nem elérhető", "Non disponibile", "利用不可", "사용 불가",
            "Niedostępne", "Indisponível", "Indisponível",
            "Nedostupné", "No disponible", "Ej tillgänglig",
            "ไม่พร้อมใช้งาน", "Kullanılamıyor", "Không khả dụng",
        ],
    ),
    (
        "common.settings",
        [
            "Settings", "Налаштування", "Настройки", "الإعدادات",
            "Настройки", "设置", "設定", "Nastavení",
            "Instellingen", "Paramètres", "Einstellungen", "Ρυθμίσεις",
            "Beállítások", "Impostazioni", "設定", "설정",
            "Ustawienia", "Configurações", "Definições",
            "Nastavenia", "Configuración", "Inställningar",
            "การตั้งค่า", "Ayarlar", "Cài đặt",
        ],
    ),
    (
        "common.open_settings",
        [
            "Open Settings", "Відкрити налаштування", "Открыть настройки", "فتح الإعدادات",
            "Отвори настройки", "打开设置", "開啟設定", "Otevřít nastavení",
            "Instellingen openen", "Ouvrir paramètres", "Einstellungen öffnen", "Άνοιγμα ρυθμίσεων",
            "Beállítások megnyitása", "Apri impostazioni", "設定を開く", "설정 열기",
            "Otwórz ustawienia", "Abrir Configurações", "Abrir Definições",
            "Otvoriť nastavenia", "Abrir ajustes", "Öppna inställningar",
            "เปิดการตั้งค่า", "Ayarları Aç", "Mở Cài đặt",
        ],
    ),
    (
        "topbar.modules_title",
        [
            "Bar Items", "Елементи панелі", "Элементы панели", "عناصر الشريط",
            "Елементи на лентата", "顶栏项目", "頂列項目", "Položky lišty",
            "Balkonderdelen", "Éléments de la barre", "Leistenelemente", "Στοιχεία γραμμής",
            "A sáv elemei", "Elementi della barra", "バーの項目", "막대 항목",
            "Elementy paska", "Itens da barra", "Itens da barra", "Položky lišty",
            "Elementos de la barra", "Objekt i fältet", "รายการบนแถบ", "Çubuk Öğeleri",
            "Mục trên thanh",
        ],
    ),
    (
        "topbar.modules_desc",
        [
            "Drag modules or use arrows to reorder and choose Show / Contextual / Hidden",
            "Перетягуйте модулі або використовуйте стрілки для порядку й вибору Показ / Контекстно / Сховано",
            "Перетаскивайте модули или используйте стрелки для порядка и режима Показ / Контекстно / Скрыто",
            "اسحب الوحدات أو استخدم الأسهم لإعادة الترتيب واختيار الوضع",
            "Плъзнете модули или използвайте стрелки за подредба и режим",
            "拖动模块或使用箭头排序，并选择 显示 / 情景显示 / 隐藏",
            "拖曳模組或使用箭頭排序，並選擇 顯示 / 情境顯示 / 隱藏",
            "Přetáhněte moduly nebo použijte šipky pro změnu pořadí a režimu",
            "Sleep modules of gebruik pijlen om te ordenen en modus te kiezen",
            "Glissez les modules ou utilisez les flèches pour réorganiser et choisir le mode",
            "Module ziehen oder Pfeile nutzen zum Sortieren und Modus wählen",
            "Σύρετε ενότητες ή χρησιμοποιήστε βέλη για ταξινόμηση και λειτουργία",
            "Húzza a modulokat vagy használja a nyilakat a sorrendhez és módhoz",
            "Trascina i moduli o usa le frecce per riordinare e scegliere la modalità",
            "ドラッグまたは矢印で並び替え、表示/状況別/非表示を選択",
            "모듈을 드래그하거나 화살표로 순서를 바꾸고 표시 모드를 선택하세요",
            "Przeciągaj moduły lub użyj strzałek, aby zmienić kolejność i tryb",
            "Arraste módulos ou use setas para reordenar e escolher o modo",
            "Arraste módulos ou use setas para reordenar e escolher o modo",
            "Presuňte moduly alebo použite šípky na zmenu poradia a režimu",
            "Arrastra módulos o usa flechas para reordenar y elegir el modo",
            "Dra moduler eller använd pilar för att ordna om och välja läge",
            "ลากโมดูลหรือใช้ลูกศรเพื่อจัดเรียงและเลือกโหมดการแสดงผล",
            "Modülleri sürükleyin veya oklarla sıralayıp görünüm modunu seçin",
            "Kéo mô-đun hoặc dùng phím mũi tên để sắp xếp và chọn chế độ",
        ],
    ),
    (
        "topbar.live_preview",
        [
            "Live TopBar Preview", "Попередній перегляд TopBar", "Предпросмотр верхней панели", "معاينة TopBar الحية",
            "Преглед на TopBar на живо", "TopBar 实时预览", "TopBar 即時預覽", "Živý náhled TopBar",
            "Live TopBar-voorbeeld", "Aperçu TopBar en direct", "Live-TopBar-Vorschau", "Ζωντανή προεπισκόπηση TopBar",
            "Élő TopBar előnézet", "Anteprima live TopBar", "TopBarライブプレビュー", "TopBar 실시간 미리보기",
            "Podgląd na żywo TopBar", "Pré-visualização do TopBar", "Pré-visualização da TopBar",
            "Živý náhľad TopBar", "Vista previa en vivo de TopBar", "Förhandsgranskning av TopBar",
            "ตัวอย่าง TopBar แบบสด", "Canlı TopBar Önizleme", "Xem trước TopBar trực tiếp",
        ],
    ),
    (
        "topbar.restore_default",
        [
            "Restore Default Layout", "Скинути до стандартного", "Сбросить по умолчанию", "استعادة التخطيط الافتراضي",
            "Възстанови стандартния ред", "恢复默认布局", "還原預設版面", "Obnovit výchozí rozložení",
            "Standaardindeling herstellen", "Rétablir la disposition par défaut", "Standardlayout wiederherstellen", "Επαναφορά προεπιλεγμένης διάταξης",
            "Alapértelmezett visszaállítása", "Ripristina predefiniti", "デフォルトレイアウトに戻す", "기본 레이아웃 복원",
            "Przywróć domyślny układ", "Restaurar Padrão", "Repor Predefinição",
            "Obnoviť predvolené rozloženie", "Restaurar diseño predeterminado", "Återställ standardlayout",
            "คืนค่าเค้าโครงเริ่มต้น", "Varsayılan Düzeni Geri Yükle", "Khôi phục bố cục mặc định",
        ],
    ),
    (
        "topbar.edit_modules",
        [
            "Edit TopBar Modules…", "Редагувати модулі TopBar…", "Редактировать модули верхней панели…", "تعديل وحدات TopBar…",
            "Редактирай модули на TopBar…", "编辑 TopBar 模块…", "編輯 TopBar 模組…", "Upravit moduly TopBar…",
            "TopBar-modules bewerken…", "Modifier les modules TopBar…", "TopBar-Module bearbeiten…", "Επεξεργασία ενοτήτων TopBar…",
            "TopBar modulok szerkesztése…", "Modifica moduli TopBar…", "TopBarモジュールを編集…", "TopBar 모듈 편집…",
            "Edytuj moduły TopBar…", "Editar Módulos do TopBar…", "Editar Módulos da TopBar…",
            "Upraviť moduly TopBar…", "Editar módulos TopBar…", "Redigera TopBar-moduler…",
            "แก้ไขโมดูล TopBar…", "TopBar Modüllerini Düzenle…", "Chỉnh sửa mô-đun TopBar…",
        ],
    ),
    (
        "topbar.mode_show",
        [
            "Show", "Показ", "Показ", "إظهار",
            "Показвай", "显示", "顯示", "Zobrazit",
            "Tonen", "Afficher", "Anzeigen", "Εμφάνιση",
            "Mutat", "Mostra", "表示", "표시",
            "Pokaż", "Mostrar", "Mostrar",
            "Zobraziť", "Mostrar", "Visa",
            "แสดง", "Göster", "Hiện",
        ],
    ),
    (
        "topbar.mode_contextual",
        [
            "When Needed", "За потреби", "По необходимости", "عند الحاجة",
            "При нужда", "需要时", "需要時", "Podle potřeby",
            "Indien nodig", "Si besoin", "Bei Bedarf", "Όταν χρειάζεται",
            "Szükség szerint", "Se serve", "必要なとき", "필요할 때",
            "W razie potrzeby", "Se necessário", "Se necessário", "Podľa potreby",
            "Si hace falta", "Vid behov", "เมื่อจำเป็น", "Gerekince",
            "Khi cần",
        ],
    ),
    (
        "topbar.mode_hidden",
        [
            "Hidden", "Сховано", "Скрыто", "مخفي",
            "Скрит", "隐藏", "隱藏", "Skryto",
            "Verborgen", "Masqué", "Versteckt", "Κρυφό",
            "Rejtett", "Nascosto", "非表示", "숨김",
            "Ukryte", "Oculto", "Oculto",
            "Skryté", "Oculto", "Dold",
            "ซ่อน", "Gizli", "Ẩn",
        ],
    ),
    (
        "topbar.drag_hint",
        [
            "Tip: Alt + Up/Down reorders selected module · Space cycles mode",
            "Підказка: Alt + Вгору/Вниз змінює порядок · Пробіл перемикає режим",
            "Подсказка: Alt + Вверх/Вниз меняет порядок · Пробел переключает режим",
            "تلميح: Alt + للأعلى/للأسفل يعيد الترتيب · المسافة تغير الوضع",
            "Съвет: Alt + Нагоре/Надолу премества · Интервал сменя режима",
            "提示：Alt + 上/下调整顺序 · 空格键切换显示模式",
            "提示：Alt + 上/下調整順序 · 空白鍵切換顯示模式",
            "Tip: Alt + Nahoru/Dolů změní pořadí · Mezerník přepíná režim",
            "Tip: Alt + Omhoog/Omlaag verplaatst · Spatie wisselt modus",
            "Astuce : Alt + Haut/Bas réordonne · Espace change le mode",
            "Tipp: Alt + Hoch/Runter sortiert um · Leertaste wechselt Modus",
            "Συμβουλή: Alt + Πάνω/Κάτω αλλάζει σειρά · Space αλλάζει λειτουργία",
            "Tipp: Alt + Fel/Le átrendezi · Szóköz váltja a módot",
            "Suggerimento: Alt + Su/Giù riordina · Spazio cambia modalità",
            "ヒント: Alt + 上下で並び替え · Spaceで表示モード切替",
            "팁: Alt + 위/아래로 순서 변경 · Space로 모드 전환",
            "Wskazówka: Alt + Góra/Dół zmienia kolejność · Spacja zmienia tryb",
            "Dica: Alt + Cima/Baixo reordena · Espaço alterna o modo",
            "Dica: Alt + Cima/Baixo reordena · Espaço alterna o modo",
            "Tip: Alt + Hore/Dole mení poradie · Medzerník prepína režim",
            "Consejo: Alt + Arriba/Abajo reordena · Espacio cambia modo",
            "Tips: Alt + Upp/Ner flyttar · Mellanslag växlar läge",
            "เคล็ดลับ: Alt + ขึ้น/ลง เพื่อจัดลำดับ · Space เพื่อสลับโหมด",
            "İpucu: Alt + Yukarı/Aşağı sıralar · Boşluk modu değiştirir",
            "Mẹo: Alt + Lên/Xuống đổi thứ tự · Phím cách đổi chế độ",
        ],
    ),
    (
        "mod.logo",
        [
            "GlassShell Menu", "Меню GlassShell", "Меню GlassShell", "قائمة GlassShell",
            "Меню GlassShell", "GlassShell 菜单", "GlassShell 選單", "Nabídka GlassShell",
            "GlassShell-menu", "Menu GlassShell", "GlassShell-Menü", "Μενού GlassShell",
            "GlassShell menü", "Menu GlassShell", "GlassShellメニュー", "GlassShell 메뉴",
            "Menu GlassShell", "Menu GlassShell", "Menu GlassShell",
            "Menu GlassShell", "Menú GlassShell", "GlassShell-meny",
            "เมนู GlassShell", "GlassShell Menüsü", "Menu GlassShell",
        ],
    ),
    (
        "mod.active_app",
        [
            "Active App Name", "Активна програма", "Активное приложение", "التطبيق النشط",
            "Активно приложение", "当前应用名称", "使用中應用程式", "Aktivní aplikace",
            "Actieve app", "App active", "Aktive App", "Ενεργή εφαρμογή",
            "Aktív alkalmazás", "App attiva", "アクティブアプリ名", "활성 앱 이름",
            "Aktywna aplikacja", "App Ativo", "App Ativa",
            "Aktívna aplikácia", "App activa", "Aktiv app",
            "แอปที่ใช้งานอยู่", "Etkin Uygulama", "Ứng dụng đang chạy",
        ],
    ),
    (
        "mod.clock",
        [
            "Clock & Calendar", "Годинник і календар", "Часы и календарь", "الساعة والتقويم",
            "Часовник и календар", "时钟与日历", "時鐘與行事曆", "Hodiny a kalendář",
            "Klok en agenda", "Horloge et calendrier", "Uhr & Kalender", "Ρολόι & Ημερολόγιο",
            "Óra és naptár", "Orologio e calendario", "時計とカレンダー", "시계 및 캘린더",
            "Zegar i kalendarz", "Relógio e Calendário", "Relógio e Calendário",
            "Hodiny a kalendár", "Reloj y calendario", "Klocka & kalender",
            "นาฬิกาและปฏิทิน", "Saat ve Takvim", "Đồng hồ & Lịch",
        ],
    ),
    (
        "mod.wifi",
        [
            "Wi-Fi", "Wi-Fi", "Wi-Fi", "واي فاي",
            "Wi-Fi", "Wi-Fi", "Wi-Fi", "Wi-Fi",
            "Wi-Fi", "Wi-Fi", "WLAN", "Wi-Fi",
            "Wi-Fi", "Wi-Fi", "Wi-Fi", "Wi-Fi",
            "Wi-Fi", "Wi-Fi", "Wi-Fi",
            "Wi-Fi", "Wi-Fi", "Wi-Fi",
            "Wi-Fi", "Wi-Fi", "Wi-Fi",
        ],
    ),
    (
        "mod.volume",
        [
            "Sound & Volume", "Звук і гучність", "Звук и громкость", "الصوت ومستواه",
            "Звук и сила", "声音与音量", "聲音與音量", "Zvuk a hlasitost",
            "Geluid en volume", "Son et volume", "Ton & Lautstärke", "Ήχος & Ένταση",
            "Hang és hangerő", "Audio e volume", "サウンドと音量", "소리 및 볼륨",
            "Dźwięk i głośność", "Som e Volume", "Som e Volume",
            "Zvuk a hlasitosť", "Sonido y volumen", "Ljud & volym",
            "เสียงและระดับเสียง", "Ses ve Düzey", "Âm thanh & Âm lượng",
        ],
    ),
    (
        "mod.battery",
        [
            "Battery", "Батарея", "Батарея", "البطارية",
            "Батерия", "电池", "電池", "Baterie",
            "Batterij", "Batterie", "Akku", "Μπαταρία",
            "Akkumulátor", "Batteria", "バッテリー", "배터리",
            "Bateria", "Bateria", "Bateria",
            "Batéria", "Batería", "Batteri",
            "แบตเตอรี่", "Pil", "Pin",
        ],
    ),
    (
        "mod.keyboard_layout",
        [
            "Keyboard Layout", "Розкладка клавіатури", "Раскладка клавиатуры", "تخطيط لوحة المفاتيح",
            "Клавиатурна подредба", "键盘布局", "鍵盤配置", "Rozložení klávesnice",
            "Toetsenbordindeling", "Disposition du clavier", "Tastaturlayout", "Διάταξη πληκτρολογίου",
            "Billentyűzetkiosztás", "Layout tastiera", "キーボード配列", "키보드 레이아웃",
            "Układ klawiatury", "Layout do Teclado", "Esquema de Teclado",
            "Rozloženie klávesnice", "Distribución de teclado", "Tangentbordslayout",
            "รูปแบบแป้นพิมพ์", "Klavye Düzeni", "Bố cục bàn phím",
        ],
    ),
    (
        "mod.control_center",
        [
            "Control Center", "Центр керування", "Пункт управления", "مركز التحكم",
            "Контролен център", "控制中心", "控制中心", "Ovládací centrum",
            "Bedieningspaneel", "Centre de contrôle", "Kontrollzentrum", "Κέντρο ελέγχου",
            "Vezérlőközpont", "Centro di controllo", "コントロールセンター", "제어 센터",
            "Centrum sterowania", "Central de Controle", "Centro de Controlo",
            "Ovládacie centrum", "Centro de control", "Kontrollcenter",
            "ศูนย์ควบคุม", "Denetim Merkezi", "Trung tâm điều khiển",
        ],
    ),
    (
        "mod.microphone",
        [
            "Microphone", "Мікрофон", "Микрофон", "الميكروفون",
            "Микрофон", "麦克风", "麥克風", "Mikrofon",
            "Microfoon", "Microphone", "Mikrofon", "Μικρόφωνο",
            "Mikrofon", "Microfono", "マイク", "마이크",
            "Mikrofon", "Microfone", "Microfone",
            "Mikrofón", "Micrófono", "Mikrofon",
            "ไมโครโฟน", "Mikrofon", "Micrô",
        ],
    ),
    (
        "mod.bluetooth",
        [
            "Bluetooth", "Bluetooth", "Bluetooth", "بلوتوث",
            "Bluetooth", "蓝牙", "藍牙", "Bluetooth",
            "Bluetooth", "Bluetooth", "Bluetooth", "Bluetooth",
            "Bluetooth", "Bluetooth", "Bluetooth", "Bluetooth",
            "Bluetooth", "Bluetooth", "Bluetooth",
            "Bluetooth", "Bluetooth", "Bluetooth",
            "บลูทูธ", "Bluetooth", "Bluetooth",
        ],
    ),
    (
        "mod.media_player",
        [
            "Media Player", "Медіаплеєр", "Медиаплеер", "مشغل الوسائط",
            "Медиен плеър", "媒体播放器", "媒體播放器", "Přehrávač médií",
            "Mediaspeler", "Lecteur multimédia", "Mediaplayer", "Αναπαραγωγή πολυμέσων",
            "Médialejátszó", "Lettore multimediale", "メディアプレーヤー", "미디어 플레이어",
            "Odtwarzacz multimediów", "Reprodutor de Mídia", "Leitor de Multimédia",
            "Prehrávač médií", "Reproductor multimedia", "Mediaspelare",
            "เครื่องเล่นสื่อ", "Medya Oynatıcı", "Trình phát phương tiện",
        ],
    ),
    (
        "mod.keep_awake",
        [
            "Keep Awake", "Не засинати", "Не засыпать", "منع السكون",
            "Не заспивай", "保持唤醒", "保持喚醒", "Udržovat vzhůru",
            "Wakker houden", "Rester éveillé", "Wach halten", "Διατήρηση ενεργού",
            "Ébren tartás", "Mantieni attivo", "スリープ防止", "화면 켜짐 유지",
            "Nie usypiaj", "Manter Ativo", "Manter Acordado",
            "Udržiavať bdelý", "Mantener despierto", "Håll vaken",
            "เปิดจอค้างไว้", "Uyanık Tut", "Giữ màn hình sáng",
        ],
    ),
    (
        "mod.display",
        [
            "Display (Optional)", "Дисплей (опційно)", "Дисплей (опция)", "الشاشة (اختياري)",
            "Дисплей (опция)", "显示器（可选）", "顯示器（選用）", "Displej (volitelně)",
            "Beeldscherm (optioneel)", "Écran (optionnel)", "Anzeige (Optional)", "Οθόνη (Προαιρετικό)",
            "Kijelző (opcionális)", "Schermo (opzionale)", "ディスプレイ（任意）", "디스플레이 (선택)",
            "Ekran (opcjonalnie)", "Tela (Opcional)", "Ecrã (Opcional)",
            "Displej (voliteľne)", "Pantalla (opcional)", "Skärm (valfritt)",
            "หน้าจอ (ตัวเลือก)", "Ekran (İsteğe bağlı)", "Màn hình (Tùy chọn)",
        ],
    ),
    (
        "mod.search",
        [
            "Spotlight Button", "Кнопка Spotlight", "Кнопка Spotlight", "زر Spotlight",
            "Бутон Spotlight", "Spotlight 按钮", "Spotlight 按鈕", "Tlačítko Spotlight",
            "Spotlight-knop", "Bouton Spotlight", "Spotlight-Taste", "Κουμπί Spotlight",
            "Spotlight gomb", "Pulsante Spotlight", "Spotlightボタン", "Spotlight 버튼",
            "Przycisk Spotlight", "Botão Spotlight", "Botão Spotlight",
            "Tlačidlo Spotlight", "Botón Spotlight", "Spotlight-knapp",
            "ปุ่ม Spotlight", "Spotlight Düğmesi", "Nút Spotlight",
        ],
    ),
    (
        "mod.system_tray",
        [
            "System Tray", "Системний трей", "Системный трей", "صينية النظام",
            "Системна област", "系统托盘", "系統匣", "Oznamovací oblast",
            "Systeemvak", "Zone de notification", "Systemtray", "Περιοχή ειδοποιήσεων",
            "Rendszertálca", "Area di notifica", "システムトレイ", "시스템 트레이",
            "Zasobnik systemowy", "Bandeja do Sistema", "Área de Notificação",
            "Systémová lišta", "Bandeja del sistema", "Meddelandefält",
            "ถาดระบบ", "Sistem Tepsisi", "Khay hệ thống",
        ],
    ),
    (
        "mic.in_use_by",
        [
            "In use by:", "Використовує:", "Использует:", "قيد الاستخدام بواسطة:",
            "Използва се от:", "正在使用：", "正在使用：", "Používá:",
            "Gebruikt door:", "Utilisé par :", "Verwendet von:", "Σε χρήση από:",
            "Használja:", "In uso da:", "使用中のアプリ:", "사용 중인 앱:",
            "Używany przez:", "Em uso por:", "Em utilização por:",
            "Používa:", "En uso por:", "Används av:",
            "กำลังใช้งานโดย:", "Kullanan:", "Đang được dùng bởi:",
        ],
    ),
    (
        "mic.active_unknown",
        [
            "Active microphone session", "Активна сесія мікрофона", "Активная сессия микрофона", "جلسة ميكروفون نشطة",
            "Активна микрофонна сесия", "麦克风正在使用中", "麥克風正在使用中", "Aktivní relace mikrofonu",
            "Actieve microfoonsessie", "Session micro active", "Aktive Mikrofonsitzung", "Ενεργή συνεδρία μικροφώνου",
            "Aktív mikrofon munkamenet", "Sessione microfono attiva", "マイク使用中", "마이크 사용 중",
            "Aktywna sesja mikrofonu", "Sessão de microfone ativa", "Sessão de microfone ativa",
            "Aktívna relácia mikrofónu", "Sesión de micrófono activa", "Aktiv mikrofonsession",
            "มีการใช้งานไมโครโฟนอยู่", "Etkin mikrofon oturumu", "Phiên micrô đang hoạt động",
        ],
    ),
    (
        "mic.idle",
        [
            "Microphone idle", "Мікрофон не використовується", "Микрофон не используется", "الميكروفون غير مستخدم",
            "Микрофонът е в покой", "麦克风空闲", "麥克風閒置", "Mikrofon nečinný",
            "Microfoon inactief", "Microphone inactif", "Mikrofon im Leerlauf", "Μικρόφωνο ανενεργό",
            "Mikrofon tétlen", "Microfono inattivo", "マイク待機中", "마이크 유휴 상태",
            "Mikrofon bezczynny", "Microfone ocioso", "Microfone inativo",
            "Mikrofón nečinný", "Micrófono inactivo", "Mikrofon inaktiv",
            "ไมโครโฟนไม่ได้ใช้งาน", "Mikrofon boşta", "Micrô đang rảnh",
        ],
    ),
    (
        "awake.active",
        [
            "Keep Awake is Active", "Режим «Не засинати» активний", "Режим «Не засыпать» активен", "منع السكون نشط",
            "Режим „Не заспивай“ е активен", "保持唤醒已启用", "保持喚醒已啟用", "Režim bdění je aktivní",
            "Wakker houden is actief", "Maintien d'éveil actif", "Wach halten aktiv", "Διατήρηση ενεργού σε ισχύ",
            "Ébren tartás aktív", "Mantieni attivo in esecuzione", "スリープ防止が有効です", "화면 켜짐 유지 활성",
            "Tryb nieusypiania aktywny", "Manter Ativo está ligado", "Manter Acordado ativo",
            "Udržiavanie bdelosti aktívne", "Mantener despierto activo", "Håll vaken är aktiv",
            "โหมดเปิดจอค้างไว้ทำงานอยู่", "Uyanık Tut Etkin", "Giữ màn hình sáng đang bật",
        ],
    ),
    (
        "awake.disable",
        [
            "Turn Off Keep Awake", "Вимкнути «Не засинати»", "Выключить «Не засыпать»", "إيقاف منع السكون",
            "Изключи „Не заспивай“", "关闭保持唤醒", "關閉保持喚醒", "Vypnout režim bdění",
            "Wakker houden uitschakelen", "Désactiver le maintien d'éveil", "Wach halten deaktivieren", "Απενεργοποίηση",
            "Ébren tartás kikapcsolása", "Disattiva Mantieni attivo", "スリープ防止をオフにする", "화면 켜짐 유지 끄기",
            "Wyłącz nieusypianie", "Desativar Manter Ativo", "Desativar Manter Acordado",
            "Vypnúť udržiavanie bdelosti", "Desactivar Mantener despierto", "Stäng av Håll vaken",
            "ปิดโหมดเปิดจอค้างไว้", "Uyanık Tut'u Kapat", "Tắt Giữ màn hình sáng",
        ],
    ),
    (
        "awake.enable",
        [
            "Turn On Keep Awake", "Увімкнути «Не засинати»", "Включить «Не засыпать»", "تشغيل منع السكون",
            "Включи „Не заспивай“", "开启保持唤醒", "開啟保持喚醒", "Zapnout režim bdění",
            "Wakker houden inschakelen", "Activer le maintien d'éveil", "Wach halten aktivieren", "Ενεργοποίηση",
            "Ébren tartás bekapcsolása", "Attiva Mantieni attivo", "スリープ防止をオンにする", "화면 켜짐 유지 켜기",
            "Włącz nieusypianie", "Ativar Manter Ativo", "Ativar Manter Acordado",
            "Zapnúť udržiavanie bdelosti", "Activar Mantener despierto", "Slå på Håll vaken",
            "เปิดโหมดเปิดจอค้างไว้", "Uyanık Tut'u Aç", "Bật Giữ màn hình sáng",
        ],
    ),
    (
        "ctx.sound_settings",
        [
            "Sound Settings…", "Налаштування звуку…", "Параметры звука…", "إعدادات الصوت…",
            "Настройки на звука…", "声音设置…", "音效設定…", "Nastavení zvuku…",
            "Geluidsinstellingen…", "Paramètres audio…", "Soundeinstellungen…", "Ρυθμίσεις ήχου…",
            "Hangbeállítások…", "Impostazioni audio…", "サウンド設定…", "소리 설정…",
            "Ustawienia dźwięku…", "Configurações de Som…", "Definições de Som…",
            "Nastavenia zvuku…", "Configuración de sonido…", "Ljudinställningar…",
            "การตั้งค่าเสียง…", "Ses Ayarları…", "Cài đặt âm thanh…",
        ],
    ),
    (
        "ctx.network_settings",
        [
            "Network Settings…", "Налаштування мережі…", "Параметры сети…", "إعدادات الشبكة…",
            "Мрежови настройки…", "网络设置…", "網路設定…", "Nastavení sítě…",
            "Netwerkinstellingen…", "Paramètres réseau…", "Netzwerkeinstellungen…", "Ρυθμίσεις δικτύου…",
            "Hálózati beállítások…", "Impostazioni di rete…", "ネットワーク設定…", "네트워크 설정…",
            "Ustawienia sieci…", "Configurações de Rede…", "Definições de Rede…",
            "Nastavenia siete…", "Configuración de red…", "Nätverksinställningar…",
            "การตั้งค่าเครือข่าย…", "Ağ Ayarları…", "Cài đặt mạng…",
        ],
    ),
    (
        "ctx.bluetooth_settings",
        [
            "Bluetooth Settings…", "Налаштування Bluetooth…", "Параметры Bluetooth…", "إعدادات البلوتوث…",
            "Bluetooth настройки…", "蓝牙设置…", "藍牙設定…", "Nastavení Bluetooth…",
            "Bluetooth-instellingen…", "Paramètres Bluetooth…", "Bluetooth-Einstellungen…", "Ρυθμίσεις Bluetooth…",
            "Bluetooth-beállítások…", "Impostazioni Bluetooth…", "Bluetooth設定…", "Bluetooth 설정…",
            "Ustawienia Bluetooth…", "Configurações Bluetooth…", "Definições Bluetooth…",
            "Nastavenia Bluetooth…", "Configuración Bluetooth…", "Bluetooth-inställningar…",
            "การตั้งค่าบลูทูธ…", "Bluetooth Ayarları…", "Cài đặt Bluetooth…",
        ],
    ),
    (
        "ctx.battery_settings",
        [
            "Battery Settings…", "Налаштування батареї…", "Параметры батареи…", "إعدادات البطارية…",
            "Настройки на батерията…", "电池设置…", "電池設定…", "Nastavení baterie…",
            "Batterij-instellingen…", "Paramètres batterie…", "Akkueinstellungen…", "Ρυθμίσεις μπαταρίας…",
            "Akkumulátor-beállítások…", "Impostazioni batteria…", "バッテリー設定…", "배터리 설정…",
            "Ustawienia baterii…", "Configurações da Bateria…", "Definições de Bateria…",
            "Nastavenia batérie…", "Configuración de batería…", "Batteriinställningar…",
            "การตั้งค่าแบตเตอรี่…", "Pil Ayarları…", "Cài đặt pin…",
        ],
    ),
    (
        "ctx.power_settings",
        [
            "Power Settings…", "Живлення та сон…", "Питание и спящий режим…", "إعدادات الطاقة…",
            "Настройки за захранване…", "电源设置…", "電源設定…", "Nastavení napájení…",
            "Energiebeheer…", "Options d'alimentation…", "Energieeinstellungen…", "Ρυθμίσεις ενέργειας…",
            "Energiagazdálkodás…", "Impostazioni risparmio energia…", "電源とスリープ…", "전원 설정…",
            "Ustawienia zasilania…", "Opções de Energia…", "Definições de Energia…",
            "Nastavenia napájania…", "Configuración de energía…", "Energialternativ…",
            "การตั้งค่าพลังงาน…", "Güç Ayarları…", "Cài đặt nguồn điện…",
        ],
    ),
    (
        "ctx.toggle_wifi",
        [
            "Toggle Wi-Fi", "Перемкнути Wi-Fi", "Переключить Wi-Fi", "تبديل Wi-Fi",
            "Превключи Wi-Fi", "切换 Wi-Fi", "切換 Wi-Fi", "Přepnout Wi-Fi",
            "Wi-Fi in-/uitschakelen", "Basculer le Wi-Fi", "WLAN umschalten", "Εναλλαγή Wi-Fi",
            "Wi-Fi váltása", "Attiva/Disattiva Wi-Fi", "Wi-Fiを切り替え", "Wi-Fi 전환",
            "Przełącz Wi-Fi", "Alternar Wi-Fi", "Alternar Wi-Fi",
            "Prepnúť Wi-Fi", "Alternar Wi-Fi", "Växla Wi-Fi",
            "สลับ Wi-Fi", "Wi-Fi'yi Değiştir", "Bật/tắt Wi-Fi",
        ],
    ),
    (
        "ctx.toggle_bt",
        [
            "Toggle Bluetooth", "Перемкнути Bluetooth", "Переключить Bluetooth", "تبديل البلوتوث",
            "Превключи Bluetooth", "切换蓝牙", "切換藍牙", "Přepnout Bluetooth",
            "Bluetooth in-/uitschakelen", "Basculer le Bluetooth", "Bluetooth umschalten", "Εναλλαγή Bluetooth",
            "Bluetooth váltása", "Attiva/Disattiva Bluetooth", "Bluetoothを切り替え", "Bluetooth 전환",
            "Przełącz Bluetooth", "Alternar Bluetooth", "Alternar Bluetooth",
            "Prepnúť Bluetooth", "Alternar Bluetooth", "Växla Bluetooth",
            "สลับบลูทูธ", "Bluetooth'u Değiştir", "Bật/tắt Bluetooth",
        ],
    ),
    (
        "ctx.toggle_mute",
        [
            "Mute / Unmute", "Вимк. / Увімк. звук", "Выкл. / Вкл. звук", "كتم / إلغاء الكتم",
            "Заглуши / Включи звук", "静音 / 取消静音", "靜音 / 取消靜音", "Ztlumit / Zrušit ztlumení",
            "Dempen / Dempen opheffen", "Couper / Rétablir le son", "Stumm / Ton an", "Σίγαση / Κατάργηση",
            "Némítás / Feloldás", "Muto / Riattiva", "ミュート切り替え", "음소거 전환",
            "Wycisz / Włącz dźwięk", "Mudo / Ativar som", "Silenciar / Repor som",
            "Stlmiť / Zapnúť zvuk", "Silenciar / Reactivar", "Tysta / Slå på ljud",
            "ปิดเสียง / เปิดเสียง", "Sesi Kapat / Aç", "Tắt tiếng / Bật tiếng",
        ],
    ),
    (
        "ctx.toggle_mic_mute",
        [
            "Mute / Unmute Mic", "Вимк. / Увімк. мікрофон", "Выкл. / Вкл. микрофон", "كتم / إلغاء كتم الميكروفون",
            "Заглуши / Включи микрофон", "静音 / 取消静音麦克风", "靜音 / 取消靜音麥克風", "Ztlumit / Zapnout mikrofon",
            "Microfoon dempen/dempen opheffen", "Couper / Rétablir le micro", "Mikrofon stumm / aktiv", "Σίγαση / Ενεργοποίηση μικροφώνου",
            "Mikrofon némítás / feloldás", "Muto / Riattiva microfono", "マイクミュート切り替え", "마이크 음소거 전환",
            "Wycisz / Włącz mikrofon", "Mudo / Ativar Microfone", "Silenciar / Repor Microfone",
            "Stlmiť / Zapnúť mikrofón", "Silenciar / Activar micrófono", "Tysta / Slå på mikrofon",
            "ปิด / เปิดเสียงไมโครโฟน", "Mikrofonu Kapat / Aç", "Tắt / Bật micrô",
        ],
    ),
    (
        "ctx.play_pause",
        [
            "Play / Pause", "Відтворення / Пауза", "Воспр. / Пауза", "تشغيل / إيقاف مؤقت",
            "Пусни / Пауза", "播放 / 暂停", "播放 / 暫停", "Přehrát / Pozastavit",
            "Afspelen / Pauzeren", "Lecture / Pause", "Wiedergabe / Pause", "Αναπαραγωγή / Παύση",
            "Lejátszás / Szünet", "Riproduci / Pausa", "再生 / 一時停止", "재생 / 일시정지",
            "Odtwórz / Pauza", "Reproduzir / Pausar", "Reproduzir / Pausar",
            "Prehrať / Pozastaviť", "Reproducir / Pausar", "Spela / Pausa",
            "เล่น / พัก", "Oynat / Duraklat", "Phát / Tạm dừng",
        ],
    ),
    (
        "ctx.next_track",
        [
            "Next Track", "Наступний трек", "Следующий трек", "المسار التالي",
            "Следваща песен", "下一曲", "下一首", "Další skladba",
            "Volgend nummer", "Piste suivante", "Nächster Titel", "Επόμενο κομμάτι",
            "Következő szám", "Brano successivo", "次のトラック", "다음 트랙",
            "Następny utwór", "Próxima Faixa", "Faixa Seguinte",
            "Ďalšia skladba", "Siguiente pista", "Nästa spår",
            "เพลงถัดไป", "Sonraki Parça", "Bài tiếp theo",
        ],
    ),
    (
        "ctx.prev_track",
        [
            "Previous Track", "Попередній трек", "Предыдущий трек", "المسار السابق",
            "Предишна песен", "上一曲", "上一首", "Předchozí skladba",
            "Vorig nummer", "Piste précédente", "Vorheriger Titel", "Προηγούμενο κομμάτι",
            "Előző szám", "Brano precedente", "前のトラック", "이전 트랙",
            "Poprzedni utwór", "Faixa Anterior", "Faixa Anterior",
            "Predchádzajúca skladba", "Pista anterior", "Föregående spår",
            "เพลงก่อนหน้า", "Önceki Parça", "Bài trước",
        ],
    ),
    (
        "wifi.password_prompt",
        [
            "Enter password", "Введіть пароль", "Введите пароль", "أدخل كلمة المرور",
            "Въведете парола", "输入密码", "輸入密碼", "Zadejte heslo",
            "Voer wachtwoord in", "Entrez le mot de passe", "Passwort eingeben", "Εισαγάγετε κωδικό",
            "Adja meg a jelszót", "Inserisci password", "パスワードを入力", "비밀번호 입력",
            "Wpisz hasło", "Digite a senha", "Introduza a palavra-passe",
            "Zadajte heslo", "Introduce la contraseña", "Ange lösenord",
            "ป้อนรหัสผ่าน", "Parolayı girin", "Nhập mật khẩu",
        ],
    ),
    (
        "wifi.connect",
        [
            "Connect", "Підключити", "Подключить", "اتصال",
            "Свързване", "连接", "連線", "Připojit",
            "Verbinden", "Connecter", "Verbinden", "Σύνδεση",
            "Csatlakozás", "Connetti", "接続", "연결",
            "Połącz", "Conectar", "Ligar",
            "Pripojiť", "Conectar", "Anslut",
            "เชื่อมต่อ", "Bağlan", "Kết nối",
        ],
    ),
    (
        "wifi.cancel",
        [
            "Cancel", "Скасувати", "Отмена", "إلغاء",
            "Отказ", "取消", "取消", "Zrušit",
            "Annuleren", "Annuler", "Abbrechen", "Ακύρωση",
            "Mégse", "Annulla", "キャンセル", "취소",
            "Anuluj", "Cancelar", "Cancelar",
            "Zrušiť", "Cancelar", "Avbryt",
            "ยกเลิก", "İptal", "Hủy",
        ],
    ),
    (
        "wifi.forget",
        [
            "Forget", "Забути", "Забыть", "نسيان",
            "Забрави", "忘记", "忘記", "Zapomenout",
            "Vergeten", "Oublier", "Vergessen", "Απομνημόνευση λήθης",
            "Elfelejtés", "Dimentica", "削除", "지우기",
            "Zapomnij", "Esquecer", "Esquecer",
            "Zabudnúť", "Olvidar", "Glöm",
            "ลืมเครือข่าย", "Unut", "Quên",
        ],
    ),
    (
        "wifi.connecting",
        [
            "Connecting…", "Підключення…", "Подключение…", "جارٍ الاتصال…",
            "Свързване…", "正在连接…", "正在連線…", "Připojování…",
            "Verbinden…", "Connexion…", "Verbinden…", "Σύνδεση…",
            "Csatlakozás…", "Connessione…", "接続中…", "연결 중…",
            "Łączenie…", "Conectando…", "A ligar…",
            "Pripájanie…", "Conectando…", "Ansluter…",
            "กำลังเชื่อมต่อ…", "Bağlanıyor…", "Đang kết nối…",
        ],
    ),
    (
        "wifi.auth_failed",
        [
            "Incorrect password or auth failed", "Неправильний пароль або помилка входу", "Неверный пароль или сбой входа", "كلمة مرور خاطئة أو فشل المصادقة",
            "Грешна парола или грешка", "密码错误或认证失败", "密碼錯誤或驗證失敗", "Nesprávné heslo nebo chyba ověření",
            "Onjuist wachtwoord", "Mot de passe incorrect", "Falsches Passwort", "Λάθος κωδικός πρόσβασης",
            "Hibás jelszó", "Password errata", "パスワードが正しくありません", "비밀번호가 올바르지 않습니다",
            "Błędne hasło", "Senha incorreta", "Palavra-passe incorreta",
            "Nesprávne heslo", "Contraseña incorrecta", "Fel lösenord",
            "รหัสผ่านไม่ถูกต้อง", "Hatalı parola", "Sai mật khẩu",
        ],
    ),
    (
        "wifi.connect_failed",
        [
            "Could not connect to network", "Не вдалося підключитися", "Не удалось подключиться", "تعذر الاتصال بالشبكة",
            "Неуспешно свързване", "无法连接到网络", "無法連線到網路", "Připojení se nezdařilo",
            "Kan geen verbinding maken", "Échec de connexion", "Verbindung fehlgeschlagen", "Αποτυχία σύνδεσης",
            "Sikertelen csatlakozás", "Connessione non riuscita", "接続できませんでした", "연결할 수 없습니다",
            "Nie można połączyć", "Falha ao conectar", "Falha ao ligar",
            "Nepodarilo sa pripojiť", "No se pudo conectar", "Kunde inte ansluta",
            "ไม่สามารถเชื่อมต่อได้", "Bağlanılamadı", "Không thể kết nối",
        ],
    ),
    (
        "wifi.open_network",
        [
            "Open", "Відкрита", "Открытая", "مفتوحة",
            "Отворена", "开放", "開放", "Otevřená",
            "Open", "Ouvert", "Offen", "Ανοιχτό",
            "Nyílt", "Aperta", "オープン", "개방형",
            "Otwarta", "Aberta", "Aberta",
            "Otvorená", "Abierta", "Öppet",
            "เปิด", "Açık", "Mở",
        ],
    ),
    (
        "wifi.show_password",
        [
            "Show", "Показати", "Показать", "إظهار",
            "Покажи", "显示", "顯示", "Zobrazit",
            "Toon", "Afficher", "Zeigen", "Εμφάνιση",
            "Mutat", "Mostra", "表示", "표시",
            "Pokaż", "Mostrar", "Mostrar",
            "Zobraziť", "Mostrar", "Visa",
            "แสดง", "Göster", "Hiện",
        ],
    ),
    (
        "wifi.hide_password",
        [
            "Hide", "Сховати", "Скрыть", "إخفاء",
            "Скрий", "隐藏", "隱藏", "Skrýt",
            "Verberg", "Masquer", "Ausblenden", "Απόκρυψη",
            "Elrejt", "Nascondi", "隠す", "숨기기",
            "Ukryj", "Ocultar", "Ocultar",
            "Skryť", "Ocultar", "Dölj",
            "ซ่อน", "Gizle", "Ẩn",
        ],
    ),
    (
        "bt.paired_devices",
        [
            "Devices", "Пристрої", "Устройства", "الأجهزة",
            "Устройства", "设备", "裝置", "Zařízení",
            "Apparaten", "Appareils", "Geräte", "Συσκευές",
            "Eszközök", "Dispositivi", "デバイス", "장치",
            "Urządzenia", "Dispositivos", "Dispositivos",
            "Zariadenia", "Dispositivos", "Enheter",
            "อุปกรณ์", "Cihazlar", "Thiết bị",
        ],
    ),
    (
        "bt.connected",
        [
            "Connected", "Підключено", "Подключено", "متصل",
            "Свързано", "已连接", "已連線", "Připojeno",
            "Verbonden", "Connecté", "Verbunden", "Συνδεδεμένο",
            "Csatlakozva", "Connesso", "接続済み", "연결됨",
            "Połączono", "Conectado", "Ligado",
            "Pripojené", "Conectado", "Ansluten",
            "เชื่อมต่อแล้ว", "Bağlı", "Đã kết nối",
        ],
    ),
    (
        "bt.paired",
        [
            "Paired", "Сполучено", "Сопряжено", "مقترن",
            "Сдвоено", "已配对", "已配對", "Spárováno",
            "Gekoppeld", "Appairé", "Gekoppelt", "Σύζευξη",
            "Párosítva", "Associato", "ペアリング済み", "페어링됨",
            "Sparowano", "Emparelhado", "Emparelhado",
            "Spárované", "Vinculado", "Parkopplad",
            "จับคู่แล้ว", "Eşleştirildi", "Đã ghép nối",
        ],
    ),
    (
        "bt.case",
        [
            "Case", "Кейс", "Кейс", "العلبة", "Калъф", "充电盒", "充電盒", "Pouzdro", "Case", "Boîtier", "Case", "Θήκη", "Tok", "Custodia", "ケース", "케이스", "Etui", "Estojo", "Caixa", "Puzdro", "Estuche", "Etui", "เคส", "Kutu", "Hộp sạc",
        ],
    ),
    (
        "bt.low_battery",
        [
            "Low battery", "Низький заряд", "Низкий заряд", "البطارية منخفضة", "Слаба батерия", "电量低", "電量不足", "Slabá baterie", "Batterij bijna leeg", "Batterie faible", "Akku schwach", "Χαμηλή μπαταρία", "Alacsony töltöttség", "Batteria scarica", "バッテリー残量が少ない", "배터리 부족", "Niski poziom baterii", "Bateria fraca", "Bateria fraca", "Slabá batéria", "Batería baja", "Låg batterinivå", "แบตเตอรี่เหลือน้อย", "Pil azaldı", "Pin yếu",
        ],
    ),
    (
        "bt.disconnected",
        [
            "Disconnected", "Відключено", "Отключено", "غير متصل",
            "Прекъснато", "已断开", "已中斷", "Odpojeno",
            "Verbinding verbroken", "Déconnecté", "Getrennt", "Αποσυνδεδεμένο",
            "Leválasztva", "Disconnesso", "切断済み", "연결 해제됨",
            "Rozłączono", "Desconectado", "Desligado",
            "Odpojené", "Desconectado", "Frånkopplad",
            "ยกเลิกการเชื่อมต่อแล้ว", "Bağlantı kesildi", "Đã ngắt kết nối",
        ],
    ),
    (
        "bt.no_devices",
        [
            "No paired Bluetooth devices", "Немає сполучених пристроїв", "Нет сопряжённых устройств", "لا توجد أجهزة بلوتوث مقترنة",
            "Няма сдвоени устройства", "没有已配对的蓝牙设备", "沒有已配對的藍牙裝置", "Žádná spárovaná zařízení",
            "Geen gekoppelde apparaten", "Aucun appareil appairé", "Keine gekoppelten Geräte", "Καμία συζευγμένη συσκευή",
            "Nincs párosított eszköz", "Nessun dispositivo associato", "ペアリング済みデバイスなし", "페어링된 장치 없음",
            "Brak sparowanych urządzeń", "Nenhum dispositivo emparelhado", "Sem dispositivos emparelhados",
            "Žiadne spárované zariadenia", "Sin dispositivos vinculados", "Inga parkopplade enheter",
            "ไม่มีอุปกรณ์ที่จับคู่ไว้", "Eşleştirilmiş cihaz yok", "Không có thiết bị ghép nối",
        ],
    ),
    (
        "bt.refresh",
        [
            "Scan for devices", "Пошук пристроїв", "Поиск устройств", "بحث عن الأجهزة",
            "Търси устройства", "扫描设备", "掃描裝置", "Hledat zařízení",
            "Zoeken naar apparaten", "Rechercher des appareils", "Geräte suchen", "Αναζήτηση συσκευών",
            "Eszközök keresése", "Cerca dispositivi", "デバイスをスキャン", "장치 검색",
            "Skanuj urządzenia", "Procurar dispositivos", "Procurar dispositivos",
            "Vyhľadať zariadenia", "Buscar dispositivos", "Sök efter enheter",
            "สแกนหาอุปกรณ์", "Cihaz ara", "Quét thiết bị",
        ],
    ),
    (
        "bt.battery",
        [
            "Battery", "Батарея", "Заряд", "البطارية",
            "Батерия", "电量", "電量", "Baterie",
            "Batterij", "Batterie", "Akku", "Μπαταρία",
            "Akkumulátor", "Batteria", "バッテリー", "배터리",
            "Bateria", "Bateria", "Bateria",
            "Batéria", "Batería", "Batteri",
            "แบตเตอรี่", "Pil", "Pin",
        ],
    ),
    (
        "bt.unavailable",
        [
            "Bluetooth radio unavailable", "Bluetooth недоступний", "Bluetooth недоступен", "البلوتوث غير متاح",
            "Bluetooth недостъпен", "蓝牙不可用", "藍牙無法使用", "Bluetooth není k dispozici",
            "Bluetooth niet beschikbaar", "Bluetooth indisponible", "Bluetooth nicht verfügbar", "Το Bluetooth δεν είναι διαθέσιμο",
            "A Bluetooth nem érhető el", "Bluetooth non disponibile", "Bluetooth利用不可", "Bluetooth 사용 불가",
            "Bluetooth niedostępny", "Bluetooth indisponível", "Bluetooth indisponível",
            "Bluetooth nedostupné", "Bluetooth no disponible", "Bluetooth ej tillgänglig",
            "ไม่พร้อมใช้งาน Bluetooth", "Bluetooth kullanılamıyor", "Bluetooth không khả dụng",
        ],
    ),
    (
        "bt.connect",
        [
            "Connect", "Підключити", "Подключить", "اتصال",
            "Свързване", "连接", "連線", "Připojit",
            "Verbinden", "Connecter", "Verbinden", "Σύνδεση",
            "Csatlakozás", "Connetti", "接続", "연결",
            "Połącz", "Conectar", "Ligar",
            "Pripojiť", "Conectar", "Anslut",
            "เชื่อมต่อ", "Bağlan", "Kết nối",
        ],
    ),
    (
        "bt.disconnect",
        [
            "Disconnect", "Відключити", "Отключить", "قطع الاتصال",
            "Прекъсни", "断开", "中斷", "Odpojit",
            "Verbreken", "Déconnecter", "Trennen", "Αποσύνδεση",
            "Leválasztás", "Disconnetti", "切断", "연결 해제",
            "Rozłącz", "Desconectar", "Desligar",
            "Odpojiť", "Desconectar", "Koppla från",
            "ยกเลิกเชื่อมต่อ", "Bağlantıyı kes", "Ngắt kết nối",
        ],
    ),
    (
        "clock.24h",
        [
            "24-Hour Clock", "24-годинний формат", "24-часовой формат", "تنسيق 24 ساعة",
            "24-часов формат", "24 小时制", "24 小時制", "24hodinový formát",
            "24-uursklok", "Format 24 heures", "24-Stunden-Format", "24ωρη μορφή",
            "24 órás formátum", "Formato 24 ore", "24時間表示", "24시간 형식",
            "Format 24-godzinny", "Formato 24 horas", "Formato 24 horas",
            "24-hodinový formát", "Formato 24 horas", "24-timmarsformat",
            "นาฬิกา 24 ชั่วโมง", "24 Saat Biçimi", "Định dạng 24 giờ",
        ],
    ),
    (
        "clock.24h_desc",
        [
            "Display time in 24-hour format instead of AM/PM", "Показувати час у 24-годинному форматі замість AM/PM", "Показывать время в 24-часовом формате вместо AM/PM", "عرض الوقت بنظام 24 ساعة بدلاً من ص/م",
            "Показва часа в 24-часов формат", "以 24 小时制显示时间而非 AM/PM", "以 24 小時制顯示時間而非 AM/PM", "Zobrazit čas ve 24hodinovém formátu",
            "Tijd weergeven in 24-uursnotatie", "Afficher l'heure au format 24h", "Uhrzeit im 24-Stunden-Format anzeigen", "Εμφάνιση ώρας σε 24ωρη μορφή",
            "Idő megjelenítése 24 órás formátumban", "Mostra l'ora nel formato 24 ore", "時刻を24時間形式で表示します", "시간을 24시간 형식으로 표시",
            "Wyświetlaj czas w formacie 24-godzinnym", "Exibir hora no formato 24 horas", "Mostrar hora no formato 24 horas",
            "Zobraziť čas v 24-hodinovom formáte", "Mostrar hora en formato de 24 horas", "Visa tid i 24-timmarsformat",
            "แสดงเวลาในรูปแบบ 24 ชั่วโมง", "Saati 24 saat biçiminde göster", "Hiển thị giờ ở định dạng 24 giờ",
        ],
    ),
    (
        "clock.seconds",
        [
            "Show Seconds in Clock", "Показувати секунди", "Показывать секунды", "إظهار الثواني",
            "Показвай секунди", "在时钟中显示秒", "在時鐘中顯示秒", "Zobrazit sekundy v hodinách",
            "Seconden weergeven", "Afficher les secondes", "Sekunden anzeigen", "Εμφάνιση δευτερολέπτων",
            "Másodpercek megjelenítése", "Mostra secondi nell'orologio", "時計に秒を表示", "시계에 초 표시",
            "Pokaż sekundy w zegarze", "Mostrar segundos no relógio", "Mostrar segundos no relógio",
            "Zobraziť sekundy v hodinách", "Mostrar segundos en el reloj", "Visa sekunder i klockan",
            "แสดงวินาทีในนาฬิกา", "Saatte saniyeyi göster", "Hiển thị giây trên đồng hồ",
        ],
    ),
    (
        "clock.seconds_desc",
        [
            "Updates clock every second",
            "Оновлює годинник щосекунди",
            "Обновляет часы каждую секунду",
            "يحدّث الساعة كل ثانية",
            "Обновява часовника всяка секунда",
            "每秒更新时钟",
            "每秒更新時鐘",
            "Aktualizuje hodiny každou sekundu",
            "Werkt de klok elke seconde bij",
            "Met à jour l'horloge chaque seconde",
            "Aktualisiert die Uhr jede Sekunde",
            "Ενημερώνει το ρολόι κάθε δευτερόλεπτο",
            "Másodpercenként frissíti az órát",
            "Aggiorna l'orologio ogni secondo",
            "時計を毎秒更新します",
            "매초 시계를 업데이트합니다",
            "Aktualizuje zegar co sekundę",
            "Atualiza o relógio a cada segundo",
            "Atualiza o relógio a cada segundo",
            "Aktualizuje hodiny každú sekundu",
            "Actualiza el reloj cada segundo",
            "Uppdaterar klockan varje sekund",
            "อัปเดตนาฬิกาทุกวินาที",
            "Saati her saniye günceller",
            "Cập nhật đồng hồ mỗi giây",
        ],
    ),
    (
        "clock.show_date",
        [
            "Show Date in Clock", "Показувати дату в годиннику", "Показывать дату в часах", "إظهار التاريخ",
            "Показвай датата", "在时钟中显示日期", "在時鐘中顯示日期", "Zobrazit datum",
            "Datum weergeven", "Afficher la date", "Datum anzeigen", "Εμφάνιση ημερομηνίας",
            "Dátum megjelenítése", "Mostra data nell'orologio", "時計に日付を表示", "시계에 날짜 표시",
            "Pokaż datę w zegarze", "Mostrar data no relógio", "Mostrar data no relógio",
            "Zobraziť dátum v hodinách", "Mostrar fecha en el reloj", "Visa datum i klockan",
            "แสดงวันที่ในนาฬิกา", "Saatte tarihi göster", "Hiển thị ngày trên đồng hồ",
        ],
    ),
    (
        "clock.show_date_desc",
        [
            "Includes month and weekday alongside the time", "Додає день тижня та місяць поруч із часом", "Добавляет день недели и месяц рядом со временем", "يتضمن الشهر واليوم بجانب الوقت",
            "Включва месец и ден до часа", "在时间旁显示月份和星期", "在時間旁顯示月份和星期", "Zobrazí měsíc a den vedle času",
            "Toont maand en weekdag bij de tijd", "Inclut le mois et le jour avec l'heure", "Zeigt Monat und Wochentag neben der Uhrzeit", "Εμφανίζει μήνα και ημέρα δίπλα στην ώρα",
            "Megjeleníti a hónapot és a napot", "Include mese e giorno accanto all'ora", "時刻の横に月と曜日を表示します", "시간 옆에 월과 요일 표시",
            "Wyświetla miesiąc i dzień obok godziny", "Inclui mês e dia ao lado da hora", "Inclui mês e dia junto à hora",
            "Zobrazí mesiac a deň pri čase", "Incluye mes y día junto a la hora", "Visar månad och veckodag med tiden",
            "แสดงเดือนและวันข้างเวลา", "Saatin yanında ay ve günü gösterir", "Hiển thị tháng và ngày cạnh giờ",
        ],
    ),
    (
        "cal.today",
        [
            "Today", "Сьогодні", "Сегодня", "اليوم",
            "Днес", "今天", "今天", "Dnes",
            "Vandaag", "Aujourd'hui", "Heute", "Σήμερα",
            "Ma", "Oggi", "今日", "오늘",
            "Dzisiaj", "Hoje", "Hoje",
            "Dnes", "Hoy", "Idag",
            "วันนี้", "Bugün", "Hôm nay",
        ],
    ),
    (
        "cal.notifications_title",
        [
            "Notifications", "Сповіщення", "Уведомления", "الإشعارات",
            "Известия", "通知", "通知", "Oznámení",
            "Meldingen", "Notifications", "Benachrichtigungen", "Ειδοποιήσεις",
            "Értesítések", "Notifiche", "通知", "알림",
            "Powiadomienia", "Notificações", "Notificações",
            "Oznámenia", "Notificaciones", "Aviseringar",
            "การแจ้งเตือน", "Bildirimler", "Thông báo",
        ],
    ),
    (
        "cal.notifications_win_managed",
        [
            "Managed by Windows Notification Center", "Керується Центром сповіщень Windows", "Управляется Центром уведомлений Windows", "تُدار عبر مركز إشعارات Windows",
            "Управлява се от центъра за известия на Windows", "由 Windows 通知中心管理", "由 Windows 通知中心管理", "Spravováno Centrem oznámení Windows",
            "Beheerd door Windows Meldingscentrum", "Géré par le centre de notifications Windows", "Vom Windows-Benachrichtigungscenter verwaltet", "Διαχείριση από το Κέντρο ειδοποιήσεων Windows",
            "A Windows Értesítési központ kezeli", "Gestito dal Centro notifiche di Windows", "Windows 通知センターで管理されています", "Windows 알림 센터에서 관리됩니다",
            "Zarządzane przez Centrum powiadomień Windows", "Gerenciado pela Central de Notificações do Windows", "Gerido pelo Centro de Notificações do Windows",
            "Spravované Centrom oznámení Windows", "Administrado por el Centro de notificaciones", "Hanteras av Windows Meddelandecenter",
            "จัดการโดยศูนย์การแจ้งเตือนของ Windows", "Windows Bildirim Merkezi tarafından yönetilir", "Được quản lý bởi Trung tâm thông báo Windows",
        ],
    ),
    (
        "cal.open_notifications",
        [
            "Open Notification Center…", "Відкрити Центр сповіщень…", "Открыть Центр уведомлений…", "فتح مركز الإشعارات…",
            "Отвори центъра за известия…", "打开通知中心…", "開啟通知中心…", "Otevřít Centrum oznámení…",
            "Meldingscentrum openen…", "Ouvrir le centre de notifications…", "Benachrichtigungscenter öffnen…", "Άνοιγμα Κέντρου ειδοποιήσεων…",
            "Értesítési központ megnyitása…", "Apri Centro notifiche…", "通知センターを開く…", "알림 센터 열기…",
            "Otwórz Centrum powiadomień…", "Abrir Central de Notificações…", "Abrir Centro de Notificações…",
            "Otvoriť Centrum oznámení…", "Abrir Centro de notificaciones…", "Öppna Meddelandecenter…",
            "เปิดศูนย์การแจ้งเตือน…", "Bildirim Merkezini Aç…", "Mở Trung tâm thông báo…",
        ],
    ),
    (
        "logo.reload_ui",
        [
            "Reload Interface", "Перезавантажити інтерфейс", "Перезагрузить интерфейс", "إعادة تحميل الواجهة",
            "Презареди интерфейса", "重新加载界面", "重新載入介面", "Znovu načíst rozhraní",
            "Interface herladen", "Recharger l'interface", "Oberfläche neu laden", "Επαναφόρτωση διεπαφής",
            "Felület újratöltése", "Ricarica interfaccia", "UIを再読み込み", "인터페이스 다시 로드",
            "Przeładuj interfejs", "Recarregar Interface", "Recarregar Interface",
            "Znova načítať rozhranie", "Recargar interfaz", "Ladda om gränssnitt",
            "โหลดอินเทอร์เฟซใหม่", "Arayüzü Yeniden Yükle", "Tải lại giao diện",
        ],
    ),
    (
        "logo.run",
        [
            "Run…", "Виконати…", "Выполнить…", "تشغيل…",
            "Изпълни…", "运行…", "執行…", "Spustit…",
            "Uitvoeren…", "Exécuter…", "Ausführen…", "Εκτέλεση…",
            "Futtatás…", "Esegui…", "ファイル名を指定して実行…", "실행…",
            "Uruchom…", "Executar…", "Executar…",
            "Spustiť…", "Ejecutar…", "Kör…",
            "เรียกใช้…", "Çalıştır…", "Chạy…",
        ],
    ),
    (
        "logo.recent_items",
        [
            "Recent Items…", "Останні файли…", "Недавние файлы…", "العناصر الأخيرة…",
            "Последни елементи…", "最近使用的项目…", "最近使用的項目…", "Nedávné položky…",
            "Recente items…", "Éléments récents…", "Zuletzt verwendet…", "Πρόσφατα στοιχεία…",
            "Legutóbbi elemek…", "Elementi recenti…", "最近使った項目…", "최근 항목…",
            "Ostatnie elementy…", "Itens Recentes…", "Itens Recentes…",
            "Nedávne položky…", "Elementos recientes…", "Senaste objekt…",
            "รายการล่าสุด…", "Son Öğeler…", "Mục gần đây…",
        ],
    ),
    (
        "logo.no_recent",
        [
            "No recent items", "Немає останніх файлів", "Нет недавних файлов", "لا توجد عناصر حديثة",
            "Няма последни елементи", "没有最近使用的项目", "沒有最近使用的項目", "Žádné nedávné položky",
            "Geen recente items", "Aucun élément récent", "Keine zuletzt verwendeten Elemente", "Δεν υπάρχουν πρόσφατα στοιχεία",
            "Nincsenek legutóbbi elemek", "Nessun elemento recente", "最近の項目はありません", "최근 항목 없음",
            "Brak ostatnich elementów", "Nenhum item recente", "Sem itens recentes",
            "Žiadne nedávne položky", "Sin elementos recientes", "Inga senaste objekt",
            "ไม่มีรายการล่าสุด", "Son öğe yok", "Không có mục gần đây",
        ],
    ),
    (
        "logo.hibernate",
        [
            "Hibernate…", "Гібернація…", "Гибернация…", "إسبات…",
            "Хибернация…", "休眠…", "休眠…", "Hibernace…",
            "Sluimerstand…", "Mise en veille prolongée…", "Ruhezustand…", "Αδρανοποίηση…",
            "Hibernálás…", "Ibernazione…", "休止状態…", "최대 절전 모드…",
            "Hibernuj…", "Hibernar…", "Hibernar…",
            "Hibernovať…", "Hibernar…", "Viloläge…",
            "ไฮเบอร์เนต…", "Hazırda Beklet…", "Ngủ đông…",
        ],
    ),
    (
        "logo.sign_out",
        [
            "Sign Out…", "Вийти з облікового запису…", "Выйти из учётной записи…", "تسجيل الخروج…",
            "Излизане…", "注销…", "登出…", "Odhlásit se…",
            "Afmelden…", "Se déconnecter…", "Abmelden…", "Αποσύνδεση…",
            "Kijelentkezés…", "Disconnetti…", "サインアウト…", "로그아웃…",
            "Wyloguj…", "Sair…", "Terminar sessão…",
            "Odhlásiť sa…", "Cerrar sesión…", "Logga ut…",
            "ออกจากระบบ…", "Oturumu Kapat…", "Đăng xuất…",
        ],
    ),
    (
        "logo.confirm_restart",
        [
            "Restart Windows now? Unsaved work may be lost.", "Перезавантажити Windows зараз? Незбережені дані можуть бути втрачені.", "Перезагрузить Windows сейчас? Несохранённые данные могут быть потеряны.", "إعادة تشغيل Windows الآن؟ قد تفقد العمل غير المحفوظ.",
            "Рестартиране на Windows сега?", "确定立即重启 Windows 吗？未保存的工作可能会丢失。", "確定立即重新啟動 Windows 嗎？未儲存的工作可能會遺失。", "Restartovat systém Windows nyní?",
            "Windows nu opnieuw opstarten?", "Redémarrer Windows maintenant ?", "Windows jetzt neu starten?", "Επανεκκίνηση των Windows τώρα;",
            "Újraindítja a Windows rendszert most?", "Riavviare Windows ora?", "今すぐ Windows を再起動しますか？", "지금 Windows를 다시 시작하시겠습니까?",
            "Uruchomić ponownie system Windows teraz?", "Reiniciar o Windows agora?", "Reiniciar o Windows agora?",
            "Reštartovať Windows teraz?", "¿Reiniciar Windows ahora?", "Starta om Windows nu?",
            "รีสตาร์ท Windows ตอนนี้หรือไม่?", "Windows şimdi yeniden başlatılsın mı?", "Khởi động lại Windows ngay bây giờ?",
        ],
    ),
    (
        "logo.confirm_shutdown",
        [
            "Shut down Windows now? Unsaved work may be lost.", "Вимкнути комп'ютер зараз? Незбережені дані можуть бути втрачені.", "Выключить компьютер сейчас? Несохранённые данные могут быть потеряны.", "إيقاف تشغيل Windows الآن؟ قد تفقد العمل غير المحفوظ.",
            "Изключване на компютъра сега?", "确定立即关闭 Windows 吗？未保存的工作可能会丢失。", "確定立即關閉 Windows 嗎？未儲存的工作可能會遺失。", "Vypnout systém Windows nyní?",
            "Windows nu afsluiten?", "Arrêter Windows maintenant ?", "Windows jetzt herunterfahren?", "Τερματισμός των Windows τώρα;",
            "Leállítja a Windows rendszert most?", "Arrestare Windows ora?", "今すぐ Windows をシャットダウンしますか？", "지금 Windows를 종료하시겠습니까?",
            "Zamknąć system Windows teraz?", "Desligar o Windows agora?", "Desligar o Windows agora?",
            "Vypnúť Windows teraz?", "¿Apagar Windows ahora?", "Stäng av Windows nu?",
            "ปิดเครื่องตอนนี้หรือไม่?", "Windows şimdi kapatılsın mı?", "Tắt máy tính ngay bây giờ?",
        ],
    ),
    (
        "logo.confirm_signout",
        [
            "Sign out of Windows? Open apps will close.", "Вийти з облікового запису Windows? Відкриті програми закриються.", "Выйти из учётной записи Windows? Открытые программы закроются.", "تسجيل الخروج من Windows؟ سيتم إغلاق التطبيقات المفتوحة.",
            "Излизане от Windows? Отворените приложения ще се затворят.", "注销 Windows 吗？打开的应用将会关闭。", "登出 Windows 嗎？開啟的應用程式將會關閉。", "Odhlásit se z Windows? Otevřené aplikace se zavřou.",
            "Afmelden bij Windows? Open apps worden gesloten.", "Se déconnecter de Windows ?", "Von Windows abmelden? Geöffnete Apps werden geschlossen.", "Αποσύνδεση από τα Windows;",
            "Kijelentkezik a Windowsból?", "Disconnettersi da Windows?", "Windows からサインアウトしますか？", "Windows에서 로그아웃하시겠습니까?",
            "Wylogować się z systemu Windows?", "Sair do Windows?", "Terminar sessão do Windows?",
            "Odhlásiť sa z Windows?", "¿Cerrar sesión en Windows?", "Logga ut från Windows?",
            "ออกจากระบบ Windows หรือไม่?", "Windows oturumu kapatılsın mı?", "Đăng xuất khỏi Windows?",
        ],
    ),
    (
        "logo.confirm_hibernate",
        [
            "Hibernate this PC now?", "Перевести ПК у режим гібернації зараз?", "Перевести ПК в режим гибернации сейчас?", "إدخال هذا الكمبيوتر في وضع الإسبات الآن؟",
            "Хибернация на компютъра сега?", "立即使此电脑进入休眠状态吗？", "立即使此電腦進入休眠狀態嗎？", "Přepnout PC do režimu hibernace?",
            "Deze pc nu in sluimerstand zetten?", "Mettre ce PC en veille prolongée ?", "Diesen PC jetzt in den Ruhezustand versetzen?", "Αδρανοποίηση υπολογιστή τώρα;",
            "Hibernálja a számítógépet most?", "Ibernare questo PC ora?", "今すぐ PC を休止状態にしますか？", "지금 PC를 최대 절전 모드로 전환하시겠습니까?",
            "Zahibernować ten komputer teraz?", "Hibernar este PC agora?", "Hibernar este PC agora?",
            "Hibernovať tento PC teraz?", "¿Hibernar este equipo ahora?", "Försätta datorn i viloläge nu?",
            "ไฮเบอร์เนตพีซีเครื่องนี้ตอนนี้หรือไม่?", "Bu bilgisayar şimdi hazırda bekletilsin mi?", "Cho máy tính này ngủ đông ngay?",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_catalog_keys_are_unique_and_non_empty_for_all_25_languages() {
        let mut seen = std::collections::HashSet::new();
        let keys = catalog_keys();
        assert!(
            keys.len() >= 580,
            "Expected full 25-language catalog coverage, got {} keys",
            keys.len()
        );
        for key in &keys {
            assert!(seen.insert(*key), "Duplicate catalog key found: {key}");
            for &lang in UiLang::ALL {
                let val = translate(lang, key).unwrap_or_else(|| {
                    panic!("Missing translation for key '{key}' lang {:?}", lang)
                });
                assert!(
                    !val.trim().is_empty(),
                    "Empty translation for key '{key}' lang {:?}",
                    lang
                );
            }
        }
    }

    #[test]
    fn spot_checks_non_english_translations_across_key_scripts() {
        assert_eq!(
            translate(UiLang::Ja, "perf.gpu_title"),
            Some("GPU アクセラレーション")
        );
        assert_eq!(
            translate(UiLang::ZhCn, "tb.enable_adaptive"),
            Some("开启自适应顶部栏颜色")
        );
        assert_eq!(
            translate(UiLang::ZhTw, "tb.enable_adaptive"),
            Some("啟用自適應頂部欄顏色")
        );
        assert_eq!(
            translate(UiLang::Ar, "dock.task_manager"),
            Some("إدارة المهام")
        );
        assert_eq!(
            translate(UiLang::De, "dock.file_explorer"),
            Some("Explorer")
        );
        assert_eq!(
            translate(UiLang::Uk, "tb.empty_trash"),
            Some("Очистити кошик")
        );
        assert_eq!(
            translate(UiLang::PtBr, "menu.new_tab"),
            Some("Nova Guia  (Ctrl+T)")
        );
        assert_eq!(
            translate(UiLang::Pt, "menu.new_tab"),
            Some("Novo Separador  (Ctrl+T)")
        );
    }
}
