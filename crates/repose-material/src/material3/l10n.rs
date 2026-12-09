// Generated from Compose MP translation tables and ICU locale data.
#![allow(non_snake_case)]

use repose_core::locals::locale;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MaterialString {
    DatePickerTitle,
    DateInputTitle,
    DatePickerHeadline,
    DateInputHeadline,
    DateRangePickerTitle,
    DateRangeInputTitle,
    DatePickerSwitchToNextMonth,
    DatePickerSwitchToPreviousMonth,
    DatePickerSwitchToYearSelection,
    DatePickerSwitchToDaySelection,
    DatePickerNavigateToYearDescription,
    DatePickerSwitchToCalendarMode,
    DatePickerSwitchToInputMode,
    TimePickerDialogTitle,
    TimeInputDialogTitle,
    TimePickerAM,
    TimePickerPM,
    TimePickerHour,
    TimePickerMinute,
    TimePickerHourError,
    TimePickerMinuteError,
    TimePickerToggleKeyboard,
    TimePickerToggleTouch,
    TimePickerHourSelection,
    TimePickerMinuteSelection,
    NavigationMenu,
    CloseDrawer,
    WideNavigationRailPaneTitle,
    CloseSheet,
    BottomSheetPaneTitle,
    BottomSheetDragHandleDescription,
    Dialog,
    DefaultErrorMessage,
    MenuCollapsed,
    MenuExpanded,
    ToggleDropdownMenu,
    SnackbarDismiss,
    SnackbarPaneTitle,
    SearchBarSearch,
    SuggestionsAvailable,
    TimePickerToggleScroll,
    DatePickerTodayDescription,
    DatePickerYearPickerPaneTitle,
}

fn localized(lang: &str, id: MaterialString) -> Option<&'static str> {
    match lang {
        "ar" => match id {
            MaterialString::DatePickerTitle => Some("اختيار تاريخ"),
            MaterialString::DateInputTitle => Some("اختيار تاريخ"),
            MaterialString::DatePickerHeadline => Some("التاريخ المحدَّد"),
            MaterialString::DateInputHeadline => Some("التاريخ الذي تم إدخاله"),
            MaterialString::DateRangePickerTitle => Some("اختيار التواريخ"),
            MaterialString::DateRangeInputTitle => Some("إدخال التواريخ"),
            MaterialString::DatePickerSwitchToNextMonth => Some("التغيير إلى الشهر التالي"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("التغيير إلى الشهر السابق"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("يمكنك تفعيل الخيار لتغيير السنة")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("يمكنك تفعيل الخيار لتغيير الشهر والتاريخ")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("‏الانتقال إلى سنة %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("التبديل إلى وضع \"الإدخال في التقويم\"")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("التبديل إلى \"وضع إدخال النص\""),
            MaterialString::TimePickerDialogTitle => Some("اختيار الوقت"),
            MaterialString::TimeInputDialogTitle => Some("إدخال الوقت"),
            MaterialString::TimePickerAM => Some("ص"),
            MaterialString::TimePickerPM => Some("م"),
            MaterialString::TimePickerHour => Some("ساعة"),
            MaterialString::TimePickerMinute => Some("دقيقة"),
            MaterialString::TimePickerHourError => Some("الساعة: بين 1 و12"),
            MaterialString::TimePickerMinuteError => Some("الدقيقة: بين 0 و59"),
            MaterialString::TimePickerToggleKeyboard => Some("التبديل إلى وضع \"إدخال النص\""),
            MaterialString::TimePickerToggleTouch => Some("التبديل إلى وضع \"الساعة\""),
            MaterialString::TimePickerHourSelection => Some("اختيار الساعة"),
            MaterialString::TimePickerMinuteSelection => Some("اختيار الدقائق"),
            MaterialString::NavigationMenu => Some("قائمة تنقل"),
            MaterialString::CloseDrawer => Some("إغلاق قائمة التنقل"),
            MaterialString::WideNavigationRailPaneTitle => Some("شريط التنقّل"),
            MaterialString::CloseSheet => Some("إغلاق الورقة"),
            MaterialString::BottomSheetPaneTitle => Some("بطاقة سفلية"),
            MaterialString::BottomSheetDragHandleDescription => Some("مقبض السحب"),
            MaterialString::Dialog => Some("مربّع حوار"),
            MaterialString::DefaultErrorMessage => Some("إدخال غير صالح"),
            MaterialString::MenuCollapsed => Some("مصغَّرة"),
            MaterialString::MenuExpanded => Some("موسَّعة"),
            MaterialString::ToggleDropdownMenu => Some("توسيع القائمة المنسدلة أو تصغيرها"),
            MaterialString::SnackbarDismiss => Some("إغلاق"),
            MaterialString::SnackbarPaneTitle => Some("تنبيه"),
            MaterialString::SearchBarSearch => Some("شريط بحث"),
            MaterialString::SuggestionsAvailable => Some("إليك الاقتراحات"),
            MaterialString::TimePickerToggleScroll => Some("التبديل إلى وضع الانتقال"),
            MaterialString::DatePickerTodayDescription => Some("اليوم"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("أداة اختيار السنوات مرئية"),
            _ => None,
        },
        "cs" => match id {
            MaterialString::DatePickerTitle => Some("Výběr data"),
            MaterialString::DateInputTitle => Some("Vyberte datum"),
            MaterialString::DatePickerHeadline => Some("Vybrané datum"),
            MaterialString::DateInputHeadline => Some("Zadané datum"),
            MaterialString::DateRangePickerTitle => Some("Vyberte data"),
            MaterialString::DateRangeInputTitle => Some("Zadejte data"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Přejít na další měsíc"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Přejít na předchozí měsíc"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Aktivací změníte rok"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktivací změníte měsíc a datum")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Přejít na rok %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Přepnout na režim zadávání pomocí kalendáře")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Přepnout na režim zadávání textu"),
            MaterialString::TimePickerDialogTitle => Some("Vyberte čas"),
            MaterialString::TimeInputDialogTitle => Some("Zadejte čas"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Hodina"),
            MaterialString::TimePickerMinute => Some("Minuta"),
            MaterialString::TimePickerHourError => Some("Hodina musí být 1–12"),
            MaterialString::TimePickerMinuteError => Some("Minuta musí být 0–59"),
            MaterialString::TimePickerToggleKeyboard => Some("Přepnout na režim zadávání textu"),
            MaterialString::TimePickerToggleTouch => Some("Přepnout na režim hodin"),
            MaterialString::TimePickerHourSelection => Some("Vybrat hodinu"),
            MaterialString::TimePickerMinuteSelection => Some("Vyberte minuty"),
            MaterialString::NavigationMenu => Some("Navigační nabídka"),
            MaterialString::CloseDrawer => Some("Zavřít navigační panel"),
            MaterialString::WideNavigationRailPaneTitle => Some("Navigační sloupec"),
            MaterialString::CloseSheet => Some("Zavřít sešit"),
            MaterialString::BottomSheetPaneTitle => Some("Spodní panel"),
            MaterialString::BottomSheetDragHandleDescription => Some("Úchyt pro přetažení"),
            MaterialString::Dialog => Some("Dialogové okno"),
            MaterialString::DefaultErrorMessage => Some("Neplatný údaj"),
            MaterialString::MenuCollapsed => Some("Sbaleno"),
            MaterialString::MenuExpanded => Some("Rozbaleno"),
            MaterialString::ToggleDropdownMenu => Some("Přepnout rozbalovací nabídku"),
            MaterialString::SnackbarDismiss => Some("Zavřít"),
            MaterialString::SnackbarPaneTitle => Some("Upozornění"),
            MaterialString::SearchBarSearch => Some("Vyhledávání"),
            MaterialString::SuggestionsAvailable => Some("Níže jsou k dispozici návrhy"),
            MaterialString::TimePickerToggleScroll => Some("Přepnout na režim posouvání"),
            MaterialString::DatePickerTodayDescription => Some("Dnes"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Je zobrazen výběr roku"),
            _ => None,
        },
        "de" => match id {
            MaterialString::DatePickerTitle => Some("Datum auswählen"),
            MaterialString::DateInputTitle => Some("Datum auswählen"),
            MaterialString::DatePickerHeadline => Some("Ausgewähltes Datum"),
            MaterialString::DateInputHeadline => Some("Eingabedatum"),
            MaterialString::DateRangePickerTitle => Some("Daten auswählen"),
            MaterialString::DateRangeInputTitle => Some("Daten eingeben"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Zum nächsten Monat wechseln"),
            MaterialString::DatePickerSwitchToPreviousMonth => {
                Some("Zum vorherigen Monat wechseln")
            }
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Aktivieren, um das Jahr zu ändern")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktivieren, um den Monat und das Datum zu ändern")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Zum Jahr %1$s wechseln"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("In den Kalendereingabemodus wechseln")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("In den Texteingabemodus wechseln"),
            MaterialString::TimePickerDialogTitle => Some("Uhrzeit auswählen"),
            MaterialString::TimeInputDialogTitle => Some("Uhrzeit eingeben"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("Nachmittags"),
            MaterialString::TimePickerHour => Some("Stunde"),
            MaterialString::TimePickerMinute => Some("Minute"),
            MaterialString::TimePickerHourError => Some("Zulässige Werte: 1–12"),
            MaterialString::TimePickerMinuteError => Some("Zulässige Werte: 0–59"),
            MaterialString::TimePickerToggleKeyboard => Some("In den Texteingabemodus wechseln"),
            MaterialString::TimePickerToggleTouch => Some("In den Uhrmodus wechseln"),
            MaterialString::TimePickerHourSelection => Some("Stunde auswählen"),
            MaterialString::TimePickerMinuteSelection => Some("Minuten auswählen"),
            MaterialString::NavigationMenu => Some("Navigationsmenü"),
            MaterialString::CloseDrawer => Some("Navigationsmenü schließen"),
            MaterialString::WideNavigationRailPaneTitle => Some("Navigationsstreifen"),
            MaterialString::CloseSheet => Some("Tabelle schließen"),
            MaterialString::BottomSheetPaneTitle => Some("Ansicht am unteren Rand"),
            MaterialString::BottomSheetDragHandleDescription => Some("Ziehpunkt"),
            MaterialString::Dialog => Some("Dialogfeld"),
            MaterialString::DefaultErrorMessage => Some("Ungültige Eingabe"),
            MaterialString::MenuCollapsed => Some("Minimiert"),
            MaterialString::MenuExpanded => Some("Maximiert"),
            MaterialString::ToggleDropdownMenu => Some("Drop-down-Menü maximieren/minimieren"),
            MaterialString::SnackbarDismiss => Some("Schließen"),
            MaterialString::SnackbarPaneTitle => Some("Warnmeldung"),
            MaterialString::SearchBarSearch => Some("Suche"),
            MaterialString::SuggestionsAvailable => Some("Vorschläge unten"),
            MaterialString::TimePickerToggleScroll => Some("In den Scrollmodus wechseln"),
            MaterialString::DatePickerTodayDescription => Some("Heute"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Jahresauswahl sichtbar"),
            _ => None,
        },
        "el" => match id {
            MaterialString::DatePickerTitle => Some("Επιλογή ημερομηνίας"),
            MaterialString::DateInputTitle => Some("Επιλογή ημερομηνίας"),
            MaterialString::DatePickerHeadline => Some("Επιλεγμένη ημερομηνία"),
            MaterialString::DateInputHeadline => Some("Εισαγωγή ημερομηνίας"),
            MaterialString::DateRangePickerTitle => Some("Επιλογή ημερομηνιών"),
            MaterialString::DateRangeInputTitle => Some("Εισαγωγή ημερομηνιών"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Αλλαγή στον επόμενο μήνα"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Αλλαγή στον προηγούμενο μήνα"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Ενεργοποιήστε για να αλλάξετε το έτος")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Ενεργοποιήστε για να αλλάξετε τον μήνα και την ημερομηνία")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Μετάβαση στο έτος %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Εναλλαγή στη λειτουργία εισαγωγής ημερολογίου")
            }
            MaterialString::DatePickerSwitchToInputMode => {
                Some("Εναλλαγή στη λειτουργία εισαγωγής κειμένου")
            }
            MaterialString::TimePickerDialogTitle => Some("Επιλογή ώρας"),
            MaterialString::TimeInputDialogTitle => Some("Εισαγωγή ώρας"),
            MaterialString::TimePickerAM => Some("πμ"),
            MaterialString::TimePickerPM => Some("μμ"),
            MaterialString::TimePickerHour => Some("Ώρα"),
            MaterialString::TimePickerMinute => Some("Λεπτό"),
            MaterialString::TimePickerHourError => Some("Η ώρα πρέπει να είναι μεταξύ 1–12"),
            MaterialString::TimePickerMinuteError => Some("Τα λεπτά πρέπει να είναι μεταξύ 0–59"),
            MaterialString::TimePickerToggleKeyboard => {
                Some("Εναλλαγή στη λειτουργία εισαγωγής κειμένου")
            }
            MaterialString::TimePickerToggleTouch => Some("Εναλλαγή στη λειτουργία ρολογιού"),
            MaterialString::TimePickerHourSelection => Some("Επιλογή ώρας"),
            MaterialString::TimePickerMinuteSelection => Some("Επιλογή λεπτών"),
            MaterialString::NavigationMenu => Some("Μενού πλοήγησης"),
            MaterialString::CloseDrawer => Some("Κλείσιμο του μενού πλοήγησης"),
            MaterialString::WideNavigationRailPaneTitle => Some("Στήλη πλοήγησης"),
            MaterialString::CloseSheet => Some("Κλείσιμο φύλλου"),
            MaterialString::BottomSheetPaneTitle => Some("Φύλλο κάτω μέρους"),
            MaterialString::BottomSheetDragHandleDescription => Some("Λαβή μεταφοράς"),
            MaterialString::Dialog => Some("Παράθυρο διαλόγου"),
            MaterialString::DefaultErrorMessage => Some("Μη έγκυρη καταχώριση"),
            MaterialString::MenuCollapsed => Some("Συμπτυγμένο"),
            MaterialString::MenuExpanded => Some("Αναπτυγμένο"),
            MaterialString::ToggleDropdownMenu => Some("Εναλλαγή αναπτυσσόμενου μενού"),
            MaterialString::SnackbarDismiss => Some("Παράβλεψη"),
            MaterialString::SnackbarPaneTitle => Some("Ειδοποίηση"),
            MaterialString::SearchBarSearch => Some("Αναζήτηση"),
            MaterialString::SuggestionsAvailable => Some("Προτάσεις παρακάτω"),
            MaterialString::TimePickerToggleScroll => Some("Εναλλαγή σε λειτουργία κύλισης"),
            MaterialString::DatePickerTodayDescription => Some("Σήμερα"),
            MaterialString::DatePickerYearPickerPaneTitle => {
                Some("Το εργαλείο επιλογής έτους είναι ορατό")
            }
            _ => None,
        },
        "en" => match id {
            MaterialString::DatePickerTitle => Some("Select date"),
            MaterialString::DateInputTitle => Some("Select date"),
            MaterialString::DatePickerHeadline => Some("Selected date"),
            MaterialString::DateInputHeadline => Some("Entered date"),
            MaterialString::DateRangePickerTitle => Some("Select dates"),
            MaterialString::DateRangeInputTitle => Some("Enter dates"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Change to next month"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Change to previous month"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Activate to change the year"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Activate to change month and date")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Navigate to year %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("Switch to calendar input mode"),
            MaterialString::DatePickerSwitchToInputMode => Some("Switch to text input mode"),
            MaterialString::TimePickerDialogTitle => Some("Select Time"),
            MaterialString::TimeInputDialogTitle => Some("Enter Time"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Hour"),
            MaterialString::TimePickerMinute => Some("Minute"),
            MaterialString::TimePickerHourError => Some("Hour must be 1–12"),
            MaterialString::TimePickerMinuteError => Some("Minute must be 0–59"),
            MaterialString::TimePickerToggleKeyboard => Some("Switch to text input mode"),
            MaterialString::TimePickerToggleTouch => Some("Switch to clock mode"),
            MaterialString::TimePickerHourSelection => Some("Select hour"),
            MaterialString::TimePickerMinuteSelection => Some("Select minutes"),
            MaterialString::NavigationMenu => Some("Navigation menu"),
            MaterialString::CloseDrawer => Some("Close navigation menu"),
            MaterialString::WideNavigationRailPaneTitle => Some("Navigation rail"),
            MaterialString::CloseSheet => Some("Close sheet"),
            MaterialString::BottomSheetPaneTitle => Some("Bottom Sheet"),
            MaterialString::BottomSheetDragHandleDescription => Some("Drag handle"),
            MaterialString::Dialog => Some("Dialog"),
            MaterialString::DefaultErrorMessage => Some("Invalid input"),
            MaterialString::MenuCollapsed => Some("Collapsed"),
            MaterialString::MenuExpanded => Some("Expanded"),
            MaterialString::ToggleDropdownMenu => Some("Toggle dropdown menu"),
            MaterialString::SnackbarDismiss => Some("Dismiss"),
            MaterialString::SnackbarPaneTitle => Some("Alert"),
            MaterialString::SearchBarSearch => Some("Search"),
            MaterialString::SuggestionsAvailable => Some("Suggestions below"),
            MaterialString::TimePickerToggleScroll => Some("Switch to scroll mode"),
            MaterialString::DatePickerTodayDescription => Some("Today"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Year picker visible"),
            _ => None,
        },
        "es" => match id {
            MaterialString::DatePickerTitle => Some("Seleccionar fecha"),
            MaterialString::DateInputTitle => Some("Seleccionar fecha"),
            MaterialString::DatePickerHeadline => Some("Fecha seleccionada"),
            MaterialString::DateInputHeadline => Some("Fecha introducida"),
            MaterialString::DateRangePickerTitle => Some("Seleccionar fechas"),
            MaterialString::DateRangeInputTitle => Some("Introducir fechas"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Cambiar al mes siguiente"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Cambiar al mes anterior"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Activa esta opción para cambiar el año")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Activa esta opción para cambiar el mes y la fecha")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Ir al año %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Cambiar al modo de introducción de calendario")
            }
            MaterialString::DatePickerSwitchToInputMode => {
                Some("Cambiar al modo de introducción de texto")
            }
            MaterialString::TimePickerDialogTitle => Some("Selecciona la hora"),
            MaterialString::TimeInputDialogTitle => Some("Introduce la hora"),
            MaterialString::TimePickerAM => Some("a. m."),
            MaterialString::TimePickerPM => Some("p. m."),
            MaterialString::TimePickerHour => Some("Hora"),
            MaterialString::TimePickerMinute => Some("Minutos"),
            MaterialString::TimePickerHourError => Some("La hora debe estar entre 1 y 12"),
            MaterialString::TimePickerMinuteError => Some("Los minutos deben estar entre 0 y 59"),
            MaterialString::TimePickerToggleKeyboard => Some("Cambiar al modo de escritura"),
            MaterialString::TimePickerToggleTouch => Some("Cambiar al modo de reloj"),
            MaterialString::TimePickerHourSelection => Some("Seleccionar hora"),
            MaterialString::TimePickerMinuteSelection => Some("Seleccionar minutos"),
            MaterialString::NavigationMenu => Some("Menú de navegación"),
            MaterialString::CloseDrawer => Some("Cerrar menú de navegación"),
            MaterialString::WideNavigationRailPaneTitle => Some("Barra de navegación"),
            MaterialString::CloseSheet => Some("Cerrar hoja"),
            MaterialString::BottomSheetPaneTitle => Some("Hoja inferior"),
            MaterialString::BottomSheetDragHandleDescription => Some("Controlador de arrastre"),
            MaterialString::Dialog => Some("Cuadro de diálogo"),
            MaterialString::DefaultErrorMessage => Some("Entrada no válida"),
            MaterialString::MenuCollapsed => Some("Contraído"),
            MaterialString::MenuExpanded => Some("Desplegado"),
            MaterialString::ToggleDropdownMenu => Some("Mostrar/ocultar menú desplegable"),
            MaterialString::SnackbarDismiss => Some("Cerrar"),
            MaterialString::SnackbarPaneTitle => Some("Alerta"),
            MaterialString::SearchBarSearch => Some("Buscar"),
            MaterialString::SuggestionsAvailable => Some("Sugerencias a continuación"),
            MaterialString::TimePickerToggleScroll => Some("Cambiar al modo de desplazamiento"),
            MaterialString::DatePickerTodayDescription => Some("Hoy"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Selector de año visible"),
            _ => None,
        },
        "fa" => match id {
            MaterialString::DatePickerTitle => Some("انتخاب تاریخ"),
            MaterialString::DateInputTitle => Some("انتخاب تاریخ"),
            MaterialString::DatePickerHeadline => Some("تاریخ انتخابی"),
            MaterialString::DateInputHeadline => Some("تاریخ واردشده"),
            MaterialString::DateRangePickerTitle => Some("تاریخ‌ها را انتخاب کنید"),
            MaterialString::DateRangeInputTitle => Some("تاریخ‌ها را وارد کنید"),
            MaterialString::DatePickerSwitchToNextMonth => Some("تغییر به ماه بعدی"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("تغییر به ماه قبلی"),
            MaterialString::DatePickerSwitchToYearSelection => Some("برای تغییر سال، فعال کنید"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("برای تغییر ماه و تاریخ، فعال کنید")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("‏پیمایش به سال %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("تعویض به حالت ورودی تقویم"),
            MaterialString::DatePickerSwitchToInputMode => Some("رفتن به حالت ورودی نوشتاری"),
            MaterialString::TimePickerDialogTitle => Some("انتخاب زمان"),
            MaterialString::TimeInputDialogTitle => Some("وارد کردن زمان"),
            MaterialString::TimePickerAM => Some("ق.ظ."),
            MaterialString::TimePickerPM => Some("ب.ظ."),
            MaterialString::TimePickerHour => Some("ساعت"),
            MaterialString::TimePickerMinute => Some("دقیقه"),
            MaterialString::TimePickerHourError => Some("‏مقدار مجاز ساعت: ۱‎–۱۲"),
            MaterialString::TimePickerMinuteError => Some("‏مقدار مجاز دقیقه: ۰‎–۵۹"),
            MaterialString::TimePickerToggleKeyboard => Some("رفتن به حالت ورودی نوشتاری"),
            MaterialString::TimePickerToggleTouch => Some("رفتن به حالت ساعت"),
            MaterialString::TimePickerHourSelection => Some("انتخاب ساعت"),
            MaterialString::TimePickerMinuteSelection => Some("انتخاب دقیقه"),
            MaterialString::NavigationMenu => Some("منوی پیمایش"),
            MaterialString::CloseDrawer => Some("بستن منوی پیمایش"),
            MaterialString::WideNavigationRailPaneTitle => Some("ریل پیمایش"),
            MaterialString::CloseSheet => Some("بستن برگ"),
            MaterialString::BottomSheetPaneTitle => Some("برگ زیرین"),
            MaterialString::BottomSheetDragHandleDescription => Some("دستگیره کشاندن"),
            MaterialString::Dialog => Some("کادر گفتگو"),
            MaterialString::DefaultErrorMessage => Some("ورودی نامعتبر"),
            MaterialString::MenuCollapsed => Some("جمع شد"),
            MaterialString::MenuExpanded => Some("ازهم باز شد"),
            MaterialString::ToggleDropdownMenu => Some("جمع کردن/ ازهم باز کردن منوِ کرکره‌ای"),
            MaterialString::SnackbarDismiss => Some("بستن"),
            MaterialString::SnackbarPaneTitle => Some("هشدار"),
            MaterialString::SearchBarSearch => Some("جستجو"),
            MaterialString::SuggestionsAvailable => Some("پیشنهادهای زیر"),
            MaterialString::TimePickerToggleScroll => Some("رفتن به حالت پیمایش"),
            MaterialString::DatePickerTodayDescription => Some("امروز"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("انتخاب‌گر سال نمایان است"),
            _ => None,
        },
        "fi" => match id {
            MaterialString::DatePickerTitle => Some("Valitse päivämäärä"),
            MaterialString::DateInputTitle => Some("Valitse päivämäärä"),
            MaterialString::DatePickerHeadline => Some("Valittu päivämäärä"),
            MaterialString::DateInputHeadline => Some("Lisätty päivämäärä"),
            MaterialString::DateRangePickerTitle => Some("Valitse päivämäärät"),
            MaterialString::DateRangeInputTitle => Some("Lisää päivämäärät"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Vaihda seuraavaan kuukauteen"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Vaihda edelliseen kuukauteen"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Aktivoi, jos haluat muuttaa vuotta")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktivoi, jos haluat muuttaa kuukautta ja päivämäärää")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Siirry vuoteen %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Vaihda syöttötavaksi kalenteri")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Vaihda tekstinsyöttötilaan"),
            MaterialString::TimePickerDialogTitle => Some("Valitse aika"),
            MaterialString::TimeInputDialogTitle => Some("Lisää aika"),
            MaterialString::TimePickerAM => Some("AP"),
            MaterialString::TimePickerPM => Some("IP"),
            MaterialString::TimePickerHour => Some("Tunti"),
            MaterialString::TimePickerMinute => Some("Minuutti"),
            MaterialString::TimePickerHourError => Some("Tunnin on oltava 1–12"),
            MaterialString::TimePickerMinuteError => Some("Minuutin on oltava 0–59"),
            MaterialString::TimePickerToggleKeyboard => Some("Vaihda tekstinsyöttötilaan"),
            MaterialString::TimePickerToggleTouch => Some("Vaihda kellotilaan"),
            MaterialString::TimePickerHourSelection => Some("Valitse tunti"),
            MaterialString::TimePickerMinuteSelection => Some("Valitse minuutit"),
            MaterialString::NavigationMenu => Some("Navigointivalikko"),
            MaterialString::CloseDrawer => Some("Sulje navigointivalikko"),
            MaterialString::WideNavigationRailPaneTitle => Some("Siirtymispalkki"),
            MaterialString::CloseSheet => Some("Sulje taulukko"),
            MaterialString::BottomSheetPaneTitle => Some("Alapaneeli"),
            MaterialString::BottomSheetDragHandleDescription => Some("Vetokahva"),
            MaterialString::Dialog => Some("Valintaikkuna"),
            MaterialString::DefaultErrorMessage => Some("Virheellinen syöte"),
            MaterialString::MenuCollapsed => Some("Tiivistetty"),
            MaterialString::MenuExpanded => Some("Laajennettu"),
            MaterialString::ToggleDropdownMenu => Some("Laita avattava valikko päälle"),
            MaterialString::SnackbarDismiss => Some("Ohita"),
            MaterialString::SnackbarPaneTitle => Some("Ilmoitus"),
            MaterialString::SearchBarSearch => Some("Hae"),
            MaterialString::SuggestionsAvailable => Some("Ehdotuksia alla"),
            MaterialString::TimePickerToggleScroll => Some("Vaihda vieritystilaan"),
            MaterialString::DatePickerTodayDescription => Some("Tänään"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Vuosivalitsin näkyvillä"),
            _ => None,
        },
        "fr" => match id {
            MaterialString::DatePickerTitle => Some("Sélectionner une date"),
            MaterialString::DateInputTitle => Some("Sélectionner une date"),
            MaterialString::DatePickerHeadline => Some("Date sélectionnée"),
            MaterialString::DateInputHeadline => Some("Date saisie"),
            MaterialString::DateRangePickerTitle => Some("Sélectionner des dates"),
            MaterialString::DateRangeInputTitle => Some("Saisir des dates"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Passer au mois suivant"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Passer au mois précédent"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Activer pour modifier l'année")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Activer pour modifier le mois et la date")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Accéder à l'année %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Passer au mode de saisie Agenda")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Passer au mode de saisie Texte"),
            MaterialString::TimePickerDialogTitle => Some("Sélectionner l'heure"),
            MaterialString::TimeInputDialogTitle => Some("Saisir l'heure"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Heure"),
            MaterialString::TimePickerMinute => Some("Minute"),
            MaterialString::TimePickerHourError => Some("Heure : entre 1 et 12"),
            MaterialString::TimePickerMinuteError => Some("Minute : entre 0 et 59"),
            MaterialString::TimePickerToggleKeyboard => Some("Passer au mode de saisie de texte"),
            MaterialString::TimePickerToggleTouch => Some("Passer en mode horloge"),
            MaterialString::TimePickerHourSelection => Some("Sélectionner une heure"),
            MaterialString::TimePickerMinuteSelection => Some("Sélectionner des minutes"),
            MaterialString::NavigationMenu => Some("Menu de navigation"),
            MaterialString::CloseDrawer => Some("Fermer le menu de navigation"),
            MaterialString::WideNavigationRailPaneTitle => Some("Rail de navigation"),
            MaterialString::CloseSheet => Some("Fermer la feuille"),
            MaterialString::BottomSheetPaneTitle => Some("Bottom sheet"),
            MaterialString::BottomSheetDragHandleDescription => Some("Poignée de déplacement"),
            MaterialString::Dialog => Some("Boîte de dialogue"),
            MaterialString::DefaultErrorMessage => Some("Données incorrectes"),
            MaterialString::MenuCollapsed => Some("Réduit"),
            MaterialString::MenuExpanded => Some("Développé"),
            MaterialString::ToggleDropdownMenu => Some("Activer/désactiver le menu déroulant"),
            MaterialString::SnackbarDismiss => Some("Fermer"),
            MaterialString::SnackbarPaneTitle => Some("Alerte"),
            MaterialString::SearchBarSearch => Some("Rechercher"),
            MaterialString::SuggestionsAvailable => Some("Suggestions ci-dessous"),
            MaterialString::TimePickerToggleScroll => Some("Passer en mode défilement"),
            MaterialString::DatePickerTodayDescription => Some("Aujourd'hui"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Sélecteur d'année visible"),
            _ => None,
        },
        "he" => match id {
            MaterialString::DatePickerTitle => Some("בחירת תאריך"),
            MaterialString::DateInputTitle => Some("בחירת תאריך"),
            MaterialString::DatePickerHeadline => Some("התאריך הנבחר"),
            MaterialString::DateInputHeadline => Some("התאריך שהוזן"),
            MaterialString::DateRangePickerTitle => Some("בחירת תאריכים"),
            MaterialString::DateRangeInputTitle => Some("הזנת תאריכים"),
            MaterialString::DatePickerSwitchToNextMonth => Some("מעבר לחודש הבא"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("מעבר לחודש הקודם"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("צריך להפעיל כדי לשנות את השנה")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("צריך להפעיל כדי לשנות את החודש והיום")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("‏ניווט לשנת %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("מעבר לשיטת קלט של יומן"),
            MaterialString::DatePickerSwitchToInputMode => Some("מעבר לשיטת קלט של טקסט"),
            MaterialString::TimePickerDialogTitle => Some("בחירת שעה"),
            MaterialString::TimeInputDialogTitle => Some("הזנת שעה"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("שעות"),
            MaterialString::TimePickerMinute => Some("דקות"),
            MaterialString::TimePickerHourError => Some("השעה חייבת להיות 1 עד 12"),
            MaterialString::TimePickerMinuteError => Some("הדקה חייבת להיות 0 עד 59"),
            MaterialString::TimePickerToggleKeyboard => Some("לעבור לשיטת קלט טקסט?"),
            MaterialString::TimePickerToggleTouch => Some("לעבור למצב שעון?"),
            MaterialString::TimePickerHourSelection => Some("בחירת שעה"),
            MaterialString::TimePickerMinuteSelection => Some("בחירת דקות"),
            MaterialString::NavigationMenu => Some("תפריט הניווט"),
            MaterialString::CloseDrawer => Some("סגירת תפריט הניווט"),
            MaterialString::WideNavigationRailPaneTitle => Some("פס ניווט"),
            MaterialString::CloseSheet => Some("סגירת הגיליון"),
            MaterialString::BottomSheetPaneTitle => Some("גיליון תחתון"),
            MaterialString::BottomSheetDragHandleDescription => Some("נקודת אחיזה לגרירה"),
            MaterialString::Dialog => Some("תיבת דו-שיח"),
            MaterialString::DefaultErrorMessage => Some("הקלט לא תקין"),
            MaterialString::MenuCollapsed => Some("התפריט הנפתח מכווץ"),
            MaterialString::MenuExpanded => Some("התפריט הנפתח מורחב"),
            MaterialString::ToggleDropdownMenu => Some("החלפת המצב של התפריט הנפתח"),
            MaterialString::SnackbarDismiss => Some("סגירה"),
            MaterialString::SnackbarPaneTitle => Some("התראה"),
            MaterialString::SearchBarSearch => Some("חיפוש"),
            MaterialString::SuggestionsAvailable => Some("הצעות מופיעות למטה"),
            MaterialString::TimePickerToggleScroll => Some("החלפה למצב גלילה"),
            MaterialString::DatePickerTodayDescription => Some("היום"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("בורר השנה גלוי"),
            _ => None,
        },
        "hr" => match id {
            MaterialString::DatePickerTitle => Some("Odaberite datum"),
            MaterialString::DateInputTitle => Some("Odaberite datum"),
            MaterialString::DatePickerHeadline => Some("Odabrani datum"),
            MaterialString::DateInputHeadline => Some("Datum unosa"),
            MaterialString::DateRangePickerTitle => Some("Odabir datuma"),
            MaterialString::DateRangeInputTitle => Some("Unos datuma"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Pomicanje na sljedeći mjesec"),
            MaterialString::DatePickerSwitchToPreviousMonth => {
                Some("Pomicanje na prethodni mjesec")
            }
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Aktivirajte da biste promijenili godinu")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktivirajte da biste promijenili mjesec i datum")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Prelazak u godinu %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Prijelaz na način unosa u Kalendaru")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Prijelaz na način unosa teksta"),
            MaterialString::TimePickerDialogTitle => Some("Odaberite vrijeme"),
            MaterialString::TimeInputDialogTitle => Some("Unesite vrijeme"),
            MaterialString::TimePickerAM => Some("Prijepodne"),
            MaterialString::TimePickerPM => Some("Poslijepodne"),
            MaterialString::TimePickerHour => Some("Sat"),
            MaterialString::TimePickerMinute => Some("Minuta"),
            MaterialString::TimePickerHourError => Some("Sat mora biti 1 – 12"),
            MaterialString::TimePickerMinuteError => Some("Minuta mora biti 0 – 59"),
            MaterialString::TimePickerToggleKeyboard => Some("Prijeđite na način unosa teksta"),
            MaterialString::TimePickerToggleTouch => Some("Prijeđite na način rada sata"),
            MaterialString::TimePickerHourSelection => Some("Odabir sata"),
            MaterialString::TimePickerMinuteSelection => Some("Odaberite minute"),
            MaterialString::NavigationMenu => Some("Navigacijski izbornik"),
            MaterialString::CloseDrawer => Some("Zatvaranje izbornika za navigaciju"),
            MaterialString::WideNavigationRailPaneTitle => Some("Pruga za navigaciju"),
            MaterialString::CloseSheet => Some("Zatvaranje lista"),
            MaterialString::BottomSheetPaneTitle => Some("Donja tablica"),
            MaterialString::BottomSheetDragHandleDescription => Some("Marker za povlačenje"),
            MaterialString::Dialog => Some("Dijaloški okvir"),
            MaterialString::DefaultErrorMessage => Some("Nevažeći unos"),
            MaterialString::MenuCollapsed => Some("Sažeto"),
            MaterialString::MenuExpanded => Some("Prošireno"),
            MaterialString::ToggleDropdownMenu => Some("Prekidač za padajući izbornik"),
            MaterialString::SnackbarDismiss => Some("Odbaci"),
            MaterialString::SnackbarPaneTitle => Some("Upozorenje"),
            MaterialString::SearchBarSearch => Some("Pretraživanje"),
            MaterialString::SuggestionsAvailable => Some("Prijedlozi su u nastavku"),
            MaterialString::TimePickerToggleScroll => Some("Prebacite se na način pomicanja"),
            MaterialString::DatePickerTodayDescription => Some("Danas"),
            MaterialString::DatePickerYearPickerPaneTitle => {
                Some("Vidljiv je alat za odabir godine")
            }
            _ => None,
        },
        "hu" => match id {
            MaterialString::DatePickerTitle => Some("Dátum kiválasztása"),
            MaterialString::DateInputTitle => Some("Dátum kiválasztása"),
            MaterialString::DatePickerHeadline => Some("Kiválasztott dátum"),
            MaterialString::DateInputHeadline => Some("Megadott dátum"),
            MaterialString::DateRangePickerTitle => Some("Dátumok kiválasztása"),
            MaterialString::DateRangeInputTitle => Some("Dátumok megadása"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Váltás a következő hónapra"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Váltás az előző hónapra"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Aktiválja az év módosításához")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktiválja a hónap és a dátum módosításához")
            }
            MaterialString::DatePickerNavigateToYearDescription => {
                Some("Navigálás a következő évhez: %1$s")
            }
            MaterialString::DatePickerSwitchToCalendarMode => Some("Váltás naptárbeviteli módra"),
            MaterialString::DatePickerSwitchToInputMode => Some("Váltás szövegbeviteli módra"),
            MaterialString::TimePickerDialogTitle => Some("Időpont kiválasztása"),
            MaterialString::TimeInputDialogTitle => Some("Időpont megadása"),
            MaterialString::TimePickerAM => Some("de."),
            MaterialString::TimePickerPM => Some("du."),
            MaterialString::TimePickerHour => Some("Óra"),
            MaterialString::TimePickerMinute => Some("Perc"),
            MaterialString::TimePickerHourError => Some("Az óra 1–12 lehet"),
            MaterialString::TimePickerMinuteError => Some("A perc 0–59 lehet"),
            MaterialString::TimePickerToggleKeyboard => Some("Váltás szövegbeviteli módra"),
            MaterialString::TimePickerToggleTouch => Some("Váltás óra módra"),
            MaterialString::TimePickerHourSelection => Some("Óra kiválasztása"),
            MaterialString::TimePickerMinuteSelection => Some("Perc kiválasztása"),
            MaterialString::NavigationMenu => Some("Navigációs menü"),
            MaterialString::CloseDrawer => Some("Navigációs menü bezárása"),
            MaterialString::WideNavigationRailPaneTitle => Some("Navigációs sáv"),
            MaterialString::CloseSheet => Some("Munkalap bezárása"),
            MaterialString::BottomSheetPaneTitle => Some("Alsó lap"),
            MaterialString::BottomSheetDragHandleDescription => Some("Fogópont"),
            MaterialString::Dialog => Some("Párbeszédpanel"),
            MaterialString::DefaultErrorMessage => Some("Érvénytelen adat"),
            MaterialString::MenuCollapsed => Some("Összecsukva"),
            MaterialString::MenuExpanded => Some("Kibontva"),
            MaterialString::ToggleDropdownMenu => Some("Legördülő menü átváltása"),
            MaterialString::SnackbarDismiss => Some("Elvetés"),
            MaterialString::SnackbarPaneTitle => Some("Figyelmeztetés"),
            MaterialString::SearchBarSearch => Some("Keresés"),
            MaterialString::SuggestionsAvailable => Some("Javaslatok alább"),
            MaterialString::TimePickerToggleScroll => Some("Váltás görgetési módra"),
            MaterialString::DatePickerTodayDescription => Some("Ma"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Látható az évválasztó"),
            _ => None,
        },
        "id" => match id {
            MaterialString::DatePickerTitle => Some("Pilih tanggal"),
            MaterialString::DateInputTitle => Some("Pilih tanggal"),
            MaterialString::DatePickerHeadline => Some("Tanggal yang dipilih"),
            MaterialString::DateInputHeadline => Some("Tanggal yang dimasukkan"),
            MaterialString::DateRangePickerTitle => Some("Pilih tanggal"),
            MaterialString::DateRangeInputTitle => Some("Masukkan tanggal"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Ubah ke bulan berikutnya"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Ubah ke bulan sebelumnya"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Aktifkan untuk mengubah tahun")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktifkan untuk mengubah bulan dan tanggal")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Pilih tahun %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Beralih ke mode input kalender")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Beralih ke mode input teks"),
            MaterialString::TimePickerDialogTitle => Some("Pilih Waktu"),
            MaterialString::TimeInputDialogTitle => Some("Masukkan Waktu"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Jam"),
            MaterialString::TimePickerMinute => Some("Menit"),
            MaterialString::TimePickerHourError => Some("Jam harus antara 1—12"),
            MaterialString::TimePickerMinuteError => Some("Menit harus antara 0—59"),
            MaterialString::TimePickerToggleKeyboard => Some("Beralih ke mode input teks"),
            MaterialString::TimePickerToggleTouch => Some("Beralih ke mode jam"),
            MaterialString::TimePickerHourSelection => Some("Pilih jam"),
            MaterialString::TimePickerMinuteSelection => Some("Pilih menit"),
            MaterialString::NavigationMenu => Some("Menu navigasi"),
            MaterialString::CloseDrawer => Some("Tutup menu navigasi"),
            MaterialString::WideNavigationRailPaneTitle => Some("Kolom samping navigasi"),
            MaterialString::CloseSheet => Some("Tutup sheet"),
            MaterialString::BottomSheetPaneTitle => Some("Sheet Bawah"),
            MaterialString::BottomSheetDragHandleDescription => Some("Handel geser"),
            MaterialString::Dialog => Some("Dialog"),
            MaterialString::DefaultErrorMessage => Some("Input tidak valid"),
            MaterialString::MenuCollapsed => Some("Diciutkan"),
            MaterialString::MenuExpanded => Some("Diperluas"),
            MaterialString::ToggleDropdownMenu => Some("Aktifkan/nonaktifkan menu dropdown"),
            MaterialString::SnackbarDismiss => Some("Tutup"),
            MaterialString::SnackbarPaneTitle => Some("Pemberitahuan"),
            MaterialString::SearchBarSearch => Some("Telusuri"),
            MaterialString::SuggestionsAvailable => Some("Saran di bawah"),
            MaterialString::TimePickerToggleScroll => Some("Beralih ke mode scroll"),
            MaterialString::DatePickerTodayDescription => Some("Hari ini"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Pemilih tahun terlihat"),
            _ => None,
        },
        "it" => match id {
            MaterialString::DatePickerTitle => Some("Seleziona data"),
            MaterialString::DateInputTitle => Some("Seleziona data"),
            MaterialString::DatePickerHeadline => Some("Data selezionata"),
            MaterialString::DateInputHeadline => Some("Data inserita"),
            MaterialString::DateRangePickerTitle => Some("Seleziona date"),
            MaterialString::DateRangeInputTitle => Some("Inserisci date"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Passa al mese successivo"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Passa al mese precedente"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Attiva per cambiare anno"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Attiva per cambiare mese e giorno")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Vai all'anno %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Passa alla modalità di immissione calendario")
            }
            MaterialString::DatePickerSwitchToInputMode => {
                Some("Passa alla modalità di immissione testo")
            }
            MaterialString::TimePickerDialogTitle => Some("Seleziona l'ora"),
            MaterialString::TimeInputDialogTitle => Some("Inserisci l'ora"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Ora"),
            MaterialString::TimePickerMinute => Some("Minuto"),
            MaterialString::TimePickerHourError => Some("L'ora deve essere 1-12"),
            MaterialString::TimePickerMinuteError => Some("Il minuto deve essere 0-59"),
            MaterialString::TimePickerToggleKeyboard => {
                Some("Passa alla modalità di immissione testo")
            }
            MaterialString::TimePickerToggleTouch => Some("Passa alla modalità orologio"),
            MaterialString::TimePickerHourSelection => Some("Seleziona l'ora"),
            MaterialString::TimePickerMinuteSelection => Some("Seleziona i minuti"),
            MaterialString::NavigationMenu => Some("Menu di navigazione"),
            MaterialString::CloseDrawer => Some("Chiudi il menu di navigazione"),
            MaterialString::WideNavigationRailPaneTitle => Some("Modalità di navigazione laterale"),
            MaterialString::CloseSheet => Some("Chiudi il foglio"),
            MaterialString::BottomSheetPaneTitle => Some("Riquadro inferiore"),
            MaterialString::BottomSheetDragHandleDescription => Some("Punto di trascinamento"),
            MaterialString::Dialog => Some("Finestra di dialogo"),
            MaterialString::DefaultErrorMessage => Some("Valore non valido"),
            MaterialString::MenuCollapsed => Some("Compresso"),
            MaterialString::MenuExpanded => Some("Espanso"),
            MaterialString::ToggleDropdownMenu => Some("Attiva/disattiva menu a discesa"),
            MaterialString::SnackbarDismiss => Some("Chiudi"),
            MaterialString::SnackbarPaneTitle => Some("Avviso"),
            MaterialString::SearchBarSearch => Some("Cerca"),
            MaterialString::SuggestionsAvailable => Some("Suggerimenti sotto"),
            MaterialString::TimePickerToggleScroll => Some("Passa alla modalità di scorrimento"),
            MaterialString::DatePickerTodayDescription => Some("Oggi"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Selettore dell'anno visibile"),
            _ => None,
        },
        "iw" => match id {
            MaterialString::DatePickerTitle => Some("בחירת תאריך"),
            MaterialString::DateInputTitle => Some("בחירת תאריך"),
            MaterialString::DatePickerHeadline => Some("התאריך הנבחר"),
            MaterialString::DateInputHeadline => Some("התאריך שהוזן"),
            MaterialString::DateRangePickerTitle => Some("בחירת תאריכים"),
            MaterialString::DateRangeInputTitle => Some("הזנת תאריכים"),
            MaterialString::DatePickerSwitchToNextMonth => Some("מעבר לחודש הבא"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("מעבר לחודש הקודם"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("צריך להפעיל כדי לשנות את השנה")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("צריך להפעיל כדי לשנות את החודש והיום")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("‏ניווט לשנת %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("מעבר לשיטת קלט של יומן"),
            MaterialString::DatePickerSwitchToInputMode => Some("מעבר לשיטת קלט של טקסט"),
            MaterialString::TimePickerDialogTitle => Some("בחירת שעה"),
            MaterialString::TimeInputDialogTitle => Some("הזנת שעה"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("שעות"),
            MaterialString::TimePickerMinute => Some("דקות"),
            MaterialString::TimePickerHourError => Some("השעה חייבת להיות 1 עד 12"),
            MaterialString::TimePickerMinuteError => Some("הדקה חייבת להיות 0 עד 59"),
            MaterialString::TimePickerToggleKeyboard => Some("לעבור לשיטת קלט טקסט?"),
            MaterialString::TimePickerToggleTouch => Some("לעבור למצב שעון?"),
            MaterialString::TimePickerHourSelection => Some("בחירת שעה"),
            MaterialString::TimePickerMinuteSelection => Some("בחירת דקות"),
            MaterialString::NavigationMenu => Some("תפריט הניווט"),
            MaterialString::CloseDrawer => Some("סגירת תפריט הניווט"),
            MaterialString::WideNavigationRailPaneTitle => Some("פס ניווט"),
            MaterialString::CloseSheet => Some("סגירת הגיליון"),
            MaterialString::BottomSheetPaneTitle => Some("גיליון תחתון"),
            MaterialString::BottomSheetDragHandleDescription => Some("נקודת אחיזה לגרירה"),
            MaterialString::Dialog => Some("תיבת דו-שיח"),
            MaterialString::DefaultErrorMessage => Some("הקלט לא תקין"),
            MaterialString::MenuCollapsed => Some("התפריט הנפתח מכווץ"),
            MaterialString::MenuExpanded => Some("התפריט הנפתח מורחב"),
            MaterialString::ToggleDropdownMenu => Some("החלפת המצב של התפריט הנפתח"),
            MaterialString::SnackbarDismiss => Some("סגירה"),
            MaterialString::SnackbarPaneTitle => Some("התראה"),
            MaterialString::SearchBarSearch => Some("חיפוש"),
            MaterialString::SuggestionsAvailable => Some("הצעות מופיעות למטה"),
            MaterialString::TimePickerToggleScroll => Some("החלפה למצב גלילה"),
            MaterialString::DatePickerTodayDescription => Some("היום"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("בורר השנה גלוי"),
            _ => None,
        },
        "ja" => match id {
            MaterialString::DatePickerTitle => Some("日付の選択"),
            MaterialString::DateInputTitle => Some("日付の選択"),
            MaterialString::DatePickerHeadline => Some("選択した日付"),
            MaterialString::DateInputHeadline => Some("入力された日付"),
            MaterialString::DateRangePickerTitle => Some("日付の選択"),
            MaterialString::DateRangeInputTitle => Some("日付の入力"),
            MaterialString::DatePickerSwitchToNextMonth => Some("翌月に変更"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("前月に変更"),
            MaterialString::DatePickerSwitchToYearSelection => Some("有効にすると年を変更できます"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("有効にすると月と日を変更できます")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("年に移動 %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("カレンダー入力モードに切り替え")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("テキスト入力モードに切り替え"),
            MaterialString::TimePickerDialogTitle => Some("時刻の選択"),
            MaterialString::TimeInputDialogTitle => Some("時刻の入力"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("時間"),
            MaterialString::TimePickerMinute => Some("分"),
            MaterialString::TimePickerHourError => Some("時間は 1～12 の範囲で指定してください"),
            MaterialString::TimePickerMinuteError => Some("分は 0～59 の範囲で指定してください"),
            MaterialString::TimePickerToggleKeyboard => Some("テキスト入力モードに切り替える"),
            MaterialString::TimePickerToggleTouch => Some("時計モードに切り替える"),
            MaterialString::TimePickerHourSelection => Some("時刻を選択"),
            MaterialString::TimePickerMinuteSelection => Some("分を選択"),
            MaterialString::NavigationMenu => Some("ナビゲーションメニュー"),
            MaterialString::CloseDrawer => Some("ナビゲーションメニューを閉じる"),
            MaterialString::WideNavigationRailPaneTitle => Some("ナビゲーション レール"),
            MaterialString::CloseSheet => Some("シートを閉じる"),
            MaterialString::BottomSheetPaneTitle => Some("ボトムシート"),
            MaterialString::BottomSheetDragHandleDescription => Some("ドラッグ ハンドル"),
            MaterialString::Dialog => Some("ダイアログ"),
            MaterialString::DefaultErrorMessage => Some("入力値が無効です"),
            MaterialString::MenuCollapsed => Some("閉じています"),
            MaterialString::MenuExpanded => Some("開いています"),
            MaterialString::ToggleDropdownMenu => Some("プルダウン メニューを切り替えます"),
            MaterialString::SnackbarDismiss => Some("閉じる"),
            MaterialString::SnackbarPaneTitle => Some("アラート"),
            MaterialString::SearchBarSearch => Some("検索"),
            MaterialString::SuggestionsAvailable => Some("検索候補は次のとおりです"),
            MaterialString::TimePickerToggleScroll => Some("スクロール モードに切り替え"),
            MaterialString::DatePickerTodayDescription => Some("今日"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("年の選択ツールの表示"),
            _ => None,
        },
        "ko" => match id {
            MaterialString::DatePickerTitle => Some("날짜 선택"),
            MaterialString::DateInputTitle => Some("날짜 선택"),
            MaterialString::DatePickerHeadline => Some("선택한 날짜"),
            MaterialString::DateInputHeadline => Some("입력한 날짜"),
            MaterialString::DateRangePickerTitle => Some("날짜 선택"),
            MaterialString::DateRangeInputTitle => Some("날짜 입력"),
            MaterialString::DatePickerSwitchToNextMonth => Some("다음 달로 변경"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("이전 달로 변경"),
            MaterialString::DatePickerSwitchToYearSelection => Some("활성화하여 연도 변경"),
            MaterialString::DatePickerSwitchToDaySelection => Some("활성화하여 월 및 일자 변경"),
            MaterialString::DatePickerNavigateToYearDescription => Some("%1$s년으로 이동"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("캘린더 입력 모드로 전환"),
            MaterialString::DatePickerSwitchToInputMode => Some("텍스트 입력 모드로 전환"),
            MaterialString::TimePickerDialogTitle => Some("시간 선택"),
            MaterialString::TimeInputDialogTitle => Some("시간 입력"),
            MaterialString::TimePickerAM => Some("오전"),
            MaterialString::TimePickerPM => Some("오후"),
            MaterialString::TimePickerHour => Some("시간"),
            MaterialString::TimePickerMinute => Some("분"),
            MaterialString::TimePickerHourError => Some("시간은 1~12여야 함"),
            MaterialString::TimePickerMinuteError => Some("분은 0~59여야 함"),
            MaterialString::TimePickerToggleKeyboard => Some("텍스트 입력 모드로 전환"),
            MaterialString::TimePickerToggleTouch => Some("시계 모드로 전환"),
            MaterialString::TimePickerHourSelection => Some("시간 선택"),
            MaterialString::TimePickerMinuteSelection => Some("분 선택"),
            MaterialString::NavigationMenu => Some("탐색 메뉴"),
            MaterialString::CloseDrawer => Some("탐색 메뉴 닫기"),
            MaterialString::WideNavigationRailPaneTitle => Some("탐색 레일"),
            MaterialString::CloseSheet => Some("시트 닫기"),
            MaterialString::BottomSheetPaneTitle => Some("하단 시트"),
            MaterialString::BottomSheetDragHandleDescription => Some("드래그 핸들"),
            MaterialString::Dialog => Some("대화상자"),
            MaterialString::DefaultErrorMessage => Some("입력이 잘못됨"),
            MaterialString::MenuCollapsed => Some("접힘"),
            MaterialString::MenuExpanded => Some("펼침"),
            MaterialString::ToggleDropdownMenu => Some("전환 드롭다운 메뉴"),
            MaterialString::SnackbarDismiss => Some("닫기"),
            MaterialString::SnackbarPaneTitle => Some("주의"),
            MaterialString::SearchBarSearch => Some("검색"),
            MaterialString::SuggestionsAvailable => Some("아래의 추천 검색어"),
            MaterialString::TimePickerToggleScroll => Some("스크롤 모드로 전환"),
            MaterialString::DatePickerTodayDescription => Some("오늘"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("연도 선택 도구 표시"),
            _ => None,
        },
        "nl" => match id {
            MaterialString::DatePickerTitle => Some("Datum selecteren"),
            MaterialString::DateInputTitle => Some("Datum selecteren"),
            MaterialString::DatePickerHeadline => Some("Geselecteerde datum"),
            MaterialString::DateInputHeadline => Some("Ingevulde datum"),
            MaterialString::DateRangePickerTitle => Some("Datums selecteren"),
            MaterialString::DateRangeInputTitle => Some("Datums opgeven"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Naar volgende maand gaan"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Naar vorige maand gaan"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Activeren om het jaar te wijzigen")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Activeren om maand en datum te wijzigen")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Ga naar jaar %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Overschakelen naar agenda-invoermodus")
            }
            MaterialString::DatePickerSwitchToInputMode => {
                Some("Overschakelen naar tekstinvoermodus")
            }
            MaterialString::TimePickerDialogTitle => Some("Tijd selecteren"),
            MaterialString::TimeInputDialogTitle => Some("Tijd invoeren"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Uur"),
            MaterialString::TimePickerMinute => Some("Minuut"),
            MaterialString::TimePickerHourError => Some("Uur moet 1 - 12 zijn"),
            MaterialString::TimePickerMinuteError => Some("Minuut moet 0 - 59 zijn"),
            MaterialString::TimePickerToggleKeyboard => Some("Overschakelen naar tekstinvoermodus"),
            MaterialString::TimePickerToggleTouch => Some("Overschakelen naar klokmodus"),
            MaterialString::TimePickerHourSelection => Some("Uur selecteren"),
            MaterialString::TimePickerMinuteSelection => Some("Minuten selecteren"),
            MaterialString::NavigationMenu => Some("Navigatiemenu"),
            MaterialString::CloseDrawer => Some("Navigatiemenu sluiten"),
            MaterialString::WideNavigationRailPaneTitle => Some("Navigatierail"),
            MaterialString::CloseSheet => Some("Blad sluiten"),
            MaterialString::BottomSheetPaneTitle => Some("Blad onderaan"),
            MaterialString::BottomSheetDragHandleDescription => Some("Handgreep voor slepen"),
            MaterialString::Dialog => Some("Dialoogvenster"),
            MaterialString::DefaultErrorMessage => Some("Ongeldige invoer"),
            MaterialString::MenuCollapsed => Some("Samengevouwen"),
            MaterialString::MenuExpanded => Some("Uitgevouwen"),
            MaterialString::ToggleDropdownMenu => Some("Dropdownmenu aan-/uitzetten"),
            MaterialString::SnackbarDismiss => Some("Sluiten"),
            MaterialString::SnackbarPaneTitle => Some("Melding"),
            MaterialString::SearchBarSearch => Some("Zoeken"),
            MaterialString::SuggestionsAvailable => Some("Suggesties hieronder"),
            MaterialString::TimePickerToggleScroll => Some("Wisselen naar scrollmodus"),
            MaterialString::DatePickerTodayDescription => Some("Vandaag"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Jaarselectie zichtbaar"),
            _ => None,
        },
        "pl" => match id {
            MaterialString::DatePickerTitle => Some("Wybierz datę"),
            MaterialString::DateInputTitle => Some("Wybierz datę"),
            MaterialString::DatePickerHeadline => Some("Wybrana data"),
            MaterialString::DateInputHeadline => Some("Wprowadzono datę"),
            MaterialString::DateRangePickerTitle => Some("Wybierz daty"),
            MaterialString::DateRangeInputTitle => Some("Wprowadź daty"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Zmień na następny miesiąc"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Zmień na poprzedni miesiąc"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Aktywuj, aby zmienić rok"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktywuj, aby zmienić miesiąc i datę")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Przejdź do roku %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Włącz tryb wprowadzania danych kalendarzowych")
            }
            MaterialString::DatePickerSwitchToInputMode => {
                Some("Przełącz na tryb wprowadzania tekstu")
            }
            MaterialString::TimePickerDialogTitle => Some("Wybierz godzinę"),
            MaterialString::TimeInputDialogTitle => Some("Wpisz godzinę"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Godzina"),
            MaterialString::TimePickerMinute => Some("Minuta"),
            MaterialString::TimePickerHourError => Some("Zakres godzin to 1–12"),
            MaterialString::TimePickerMinuteError => Some("Zakres minut to 0–59"),
            MaterialString::TimePickerToggleKeyboard => {
                Some("Przełącz się na tryb wprowadzania tekstu")
            }
            MaterialString::TimePickerToggleTouch => Some("Przełącz się na tryb zegara"),
            MaterialString::TimePickerHourSelection => Some("Wybierz godzinę"),
            MaterialString::TimePickerMinuteSelection => Some("Wybierz minuty"),
            MaterialString::NavigationMenu => Some("Menu nawigacyjne"),
            MaterialString::CloseDrawer => Some("Zamknij menu nawigacyjne"),
            MaterialString::WideNavigationRailPaneTitle => Some("Kolumna nawigacji"),
            MaterialString::CloseSheet => Some("Zamknij arkusz"),
            MaterialString::BottomSheetPaneTitle => Some("Plansza dolna"),
            MaterialString::BottomSheetDragHandleDescription => Some("Uchwyt do przeciągania"),
            MaterialString::Dialog => Some("Okno"),
            MaterialString::DefaultErrorMessage => Some("Nieprawidłowe dane wejściowe"),
            MaterialString::MenuCollapsed => Some("Zwinięte"),
            MaterialString::MenuExpanded => Some("Rozwinięte"),
            MaterialString::ToggleDropdownMenu => Some("Pokaż lub ukryj menu"),
            MaterialString::SnackbarDismiss => Some("Zamknij"),
            MaterialString::SnackbarPaneTitle => Some("Alert"),
            MaterialString::SearchBarSearch => Some("Szukaj"),
            MaterialString::SuggestionsAvailable => Some("Sugestie znajdziesz poniżej"),
            MaterialString::TimePickerToggleScroll => Some("Przełącz na tryb przewijania"),
            MaterialString::DatePickerTodayDescription => Some("Dzisiaj"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Widoczny selektor roku"),
            _ => None,
        },
        "pt" => match id {
            MaterialString::DatePickerTitle => Some("Selecionar data"),
            MaterialString::DateInputTitle => Some("Selecionar data"),
            MaterialString::DatePickerHeadline => Some("Data selecionada"),
            MaterialString::DateInputHeadline => Some("Data informada"),
            MaterialString::DateRangePickerTitle => Some("Selecionar datas"),
            MaterialString::DateRangeInputTitle => Some("Informar datas"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Mudar para o próximo mês"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Mudar para o mês anterior"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Ative para mudar o ano"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Ative para mudar o mês e a data")
            }
            MaterialString::DatePickerNavigateToYearDescription => {
                Some("Navegar para o ano de %1$s")
            }
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Usar o modo de entrada na agenda")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Usar o modo de entrada de texto"),
            MaterialString::TimePickerDialogTitle => Some("Selecione o horário"),
            MaterialString::TimeInputDialogTitle => Some("Insira a hora"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Hora"),
            MaterialString::TimePickerMinute => Some("Minuto"),
            MaterialString::TimePickerHourError => Some("Selecione de 1 a 12h"),
            MaterialString::TimePickerMinuteError => Some("Selecione de 0 a 59min"),
            MaterialString::TimePickerToggleKeyboard => Some("Usar o modo de entrada de texto"),
            MaterialString::TimePickerToggleTouch => Some("Mudar para o modo de relógio"),
            MaterialString::TimePickerHourSelection => Some("Selecione a hora"),
            MaterialString::TimePickerMinuteSelection => Some("Selecione os minutos"),
            MaterialString::NavigationMenu => Some("Menu de navegação"),
            MaterialString::CloseDrawer => Some("Fechar menu de navegação"),
            MaterialString::WideNavigationRailPaneTitle => Some("Coluna de navegação"),
            MaterialString::CloseSheet => Some("Fechar planilha"),
            MaterialString::BottomSheetPaneTitle => Some("Página inferior"),
            MaterialString::BottomSheetDragHandleDescription => Some("Alça de arrastar"),
            MaterialString::Dialog => Some("Caixa de diálogo"),
            MaterialString::DefaultErrorMessage => Some("Entrada inválida"),
            MaterialString::MenuCollapsed => Some("Fechado"),
            MaterialString::MenuExpanded => Some("Aberto"),
            MaterialString::ToggleDropdownMenu => Some("Ativar/desativar o menu suspenso"),
            MaterialString::SnackbarDismiss => Some("Dispensar"),
            MaterialString::SnackbarPaneTitle => Some("Alerta"),
            MaterialString::SearchBarSearch => Some("Pesquisar"),
            MaterialString::SuggestionsAvailable => Some("Sugestões abaixo"),
            MaterialString::TimePickerToggleScroll => Some("Mudar para o modo de rolagem"),
            MaterialString::DatePickerTodayDescription => Some("Hoje"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Seletor de ano visível"),
            _ => None,
        },
        "ru" => match id {
            MaterialString::DatePickerTitle => Some("Выберите дату"),
            MaterialString::DateInputTitle => Some("Выберите дату"),
            MaterialString::DatePickerHeadline => Some("Выбранная дата"),
            MaterialString::DateInputHeadline => Some("Введенная дата"),
            MaterialString::DateRangePickerTitle => Some("Выберите даты"),
            MaterialString::DateRangeInputTitle => Some("Введите даты"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Перейти к следующему месяцу"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Перейти к предыдущему месяцу"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Включите, чтобы изменить год"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Включите, чтобы изменить месяц и дату")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Переход к %1$s году"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("Перейти в режим выбора даты"),
            MaterialString::DatePickerSwitchToInputMode => Some("Перейти в режим ввода текста"),
            MaterialString::TimePickerDialogTitle => Some("Выберите время"),
            MaterialString::TimeInputDialogTitle => Some("Укажите время"),
            MaterialString::TimePickerAM => Some("AM"),
            MaterialString::TimePickerPM => Some("PM"),
            MaterialString::TimePickerHour => Some("Часы"),
            MaterialString::TimePickerMinute => Some("Минуты"),
            MaterialString::TimePickerHourError => Some("Укажите от 1 до 12 ч."),
            MaterialString::TimePickerMinuteError => Some("Укажите от 0 до 59 мин."),
            MaterialString::TimePickerToggleKeyboard => Some("Перейти в режим ввода текста"),
            MaterialString::TimePickerToggleTouch => Some("Перейти в режим часов"),
            MaterialString::TimePickerHourSelection => Some("Выбрать час"),
            MaterialString::TimePickerMinuteSelection => Some("Выберите минуты"),
            MaterialString::NavigationMenu => Some("Меню навигации"),
            MaterialString::CloseDrawer => Some("Закрыть меню навигации"),
            MaterialString::WideNavigationRailPaneTitle => Some("Боковая панель навигации"),
            MaterialString::CloseSheet => Some("Закрыть лист"),
            MaterialString::BottomSheetPaneTitle => Some("Нижний экран"),
            MaterialString::BottomSheetDragHandleDescription => Some("Маркер перемещения"),
            MaterialString::Dialog => Some("Диалоговое окно"),
            MaterialString::DefaultErrorMessage => Some("Неправильный ввод"),
            MaterialString::MenuCollapsed => Some("Свернуто"),
            MaterialString::MenuExpanded => Some("Развернуто"),
            MaterialString::ToggleDropdownMenu => Some("Показать или скрыть раскрывающееся меню"),
            MaterialString::SnackbarDismiss => Some("Закрыть"),
            MaterialString::SnackbarPaneTitle => Some("Оповещение"),
            MaterialString::SearchBarSearch => Some("Строка поиска"),
            MaterialString::SuggestionsAvailable => Some("Подсказки показаны ниже"),
            MaterialString::TimePickerToggleScroll => Some("Переключиться в режим прокрутки"),
            MaterialString::DatePickerTodayDescription => Some("Сегодня"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Отображаемый выбор года"),
            _ => None,
        },
        "sv" => match id {
            MaterialString::DatePickerTitle => Some("Välj datum"),
            MaterialString::DateInputTitle => Some("Välj datum"),
            MaterialString::DatePickerHeadline => Some("Valt datum"),
            MaterialString::DateInputHeadline => Some("Angivet datum"),
            MaterialString::DateRangePickerTitle => Some("Välj datum"),
            MaterialString::DateRangeInputTitle => Some("Ange datum"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Ändra till nästa månad"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Ändra till föregående månad"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Aktivera för att ändra år"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Aktivera för att ändra månad och datum")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Navigera till %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Byt till kalender som inmatningsläge")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Byt till text som inmatningsläge"),
            MaterialString::TimePickerDialogTitle => Some("Välj tid"),
            MaterialString::TimeInputDialogTitle => Some("Ange tid"),
            MaterialString::TimePickerAM => Some("FM"),
            MaterialString::TimePickerPM => Some("EM"),
            MaterialString::TimePickerHour => Some("Timme"),
            MaterialString::TimePickerMinute => Some("Minut"),
            MaterialString::TimePickerHourError => Some("Timmen måste vara 1–12"),
            MaterialString::TimePickerMinuteError => Some("Minuten måste vara 0–59"),
            MaterialString::TimePickerToggleKeyboard => Some("Byt till textinmatningsläge"),
            MaterialString::TimePickerToggleTouch => Some("Byt till klockläge"),
            MaterialString::TimePickerHourSelection => Some("Ange timme"),
            MaterialString::TimePickerMinuteSelection => Some("Välj minuter"),
            MaterialString::NavigationMenu => Some("Navigeringsmeny"),
            MaterialString::CloseDrawer => Some("Stäng navigeringsmenyn"),
            MaterialString::WideNavigationRailPaneTitle => Some("Navigeringsspår"),
            MaterialString::CloseSheet => Some("Stäng kalkylarket"),
            MaterialString::BottomSheetPaneTitle => Some("Ark på nedre delen av skärmen"),
            MaterialString::BottomSheetDragHandleDescription => Some("Handtag"),
            MaterialString::Dialog => Some("Dialogruta"),
            MaterialString::DefaultErrorMessage => Some("Ogiltiga indata"),
            MaterialString::MenuCollapsed => Some("Komprimerad"),
            MaterialString::MenuExpanded => Some("Utökad"),
            MaterialString::ToggleDropdownMenu => Some("Utöka/komprimera rullgardinsmeny"),
            MaterialString::SnackbarDismiss => Some("Stäng"),
            MaterialString::SnackbarPaneTitle => Some("Varning"),
            MaterialString::SearchBarSearch => Some("Sök"),
            MaterialString::SuggestionsAvailable => Some("Se förslag nedan"),
            MaterialString::TimePickerToggleScroll => Some("Byt till scrollningsläget"),
            MaterialString::DatePickerTodayDescription => Some("I dag"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Årväljaren är synlig"),
            _ => None,
        },
        "tr" => match id {
            MaterialString::DatePickerTitle => Some("Tarih seç"),
            MaterialString::DateInputTitle => Some("Tarih seç"),
            MaterialString::DatePickerHeadline => Some("Seçilen tarih"),
            MaterialString::DateInputHeadline => Some("Girilen tarih"),
            MaterialString::DateRangePickerTitle => Some("Tarihleri seçin"),
            MaterialString::DateRangeInputTitle => Some("Tarihleri girin"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Sonraki aya değiştir"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Önceki aya değiştir"),
            MaterialString::DatePickerSwitchToYearSelection => {
                Some("Yılı değiştirmek için etkinleştirin")
            }
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Ayı ve günü değiştirmek için etkinleştirin")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("%1$s yılına gidin"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("Takvim giriş moduna geç"),
            MaterialString::DatePickerSwitchToInputMode => Some("Metin giriş moduna geç"),
            MaterialString::TimePickerDialogTitle => Some("Saat Seçin"),
            MaterialString::TimeInputDialogTitle => Some("Saat Girin"),
            MaterialString::TimePickerAM => Some("ÖÖ"),
            MaterialString::TimePickerPM => Some("ÖS"),
            MaterialString::TimePickerHour => Some("Saat"),
            MaterialString::TimePickerMinute => Some("Dakika"),
            MaterialString::TimePickerHourError => Some("Saat 1-12 arasında olmalıdır"),
            MaterialString::TimePickerMinuteError => Some("Dakika 0-59 arasında olmalıdır"),
            MaterialString::TimePickerToggleKeyboard => Some("Metin giriş moduna geç"),
            MaterialString::TimePickerToggleTouch => Some("Saat moduna geç"),
            MaterialString::TimePickerHourSelection => Some("Saat seçin"),
            MaterialString::TimePickerMinuteSelection => Some("Dakikayı seçin"),
            MaterialString::NavigationMenu => Some("Gezinme menüsü"),
            MaterialString::CloseDrawer => Some("Gezinme menüsünü kapat"),
            MaterialString::WideNavigationRailPaneTitle => Some("Gezinme sütunu"),
            MaterialString::CloseSheet => Some("Sayfayı kapat"),
            MaterialString::BottomSheetPaneTitle => Some("Alt Sayfa"),
            MaterialString::BottomSheetDragHandleDescription => Some("Sürükleme tutamacı"),
            MaterialString::Dialog => Some("Dialog"),
            MaterialString::DefaultErrorMessage => Some("Geçersiz giriş"),
            MaterialString::MenuCollapsed => Some("Daraltıldı"),
            MaterialString::MenuExpanded => Some("Genişletildi"),
            MaterialString::ToggleDropdownMenu => Some("Açılır menüyü açın/kapatın"),
            MaterialString::SnackbarDismiss => Some("Kapat"),
            MaterialString::SnackbarPaneTitle => Some("Uyarı"),
            MaterialString::SearchBarSearch => Some("Arama"),
            MaterialString::SuggestionsAvailable => Some("Önerileri aşağıda bulabilirsiniz"),
            MaterialString::TimePickerToggleScroll => Some("Kaydırma moduna geç"),
            MaterialString::DatePickerTodayDescription => Some("Bugün"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Yıl seçici görünür durumda"),
            _ => None,
        },
        "uk" => match id {
            MaterialString::DatePickerTitle => Some("Виберіть дату"),
            MaterialString::DateInputTitle => Some("Виберіть дату"),
            MaterialString::DatePickerHeadline => Some("Вибрана дата"),
            MaterialString::DateInputHeadline => Some("Введена дата"),
            MaterialString::DateRangePickerTitle => Some("Виберіть дати"),
            MaterialString::DateRangeInputTitle => Some("Введіть дати"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Перейти до наступного місяця"),
            MaterialString::DatePickerSwitchToPreviousMonth => {
                Some("Перейти до попереднього місяця")
            }
            MaterialString::DatePickerSwitchToYearSelection => Some("Активуйте, щоб змінити рік"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Активуйте, щоб змінити місяць і дату")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Перейти до %1$s року"),
            MaterialString::DatePickerSwitchToCalendarMode => {
                Some("Перейти в режим введення в календарі")
            }
            MaterialString::DatePickerSwitchToInputMode => Some("Перейти в режим введення тексту"),
            MaterialString::TimePickerDialogTitle => Some("Виберіть час"),
            MaterialString::TimeInputDialogTitle => Some("Введіть час"),
            MaterialString::TimePickerAM => Some("ДП"),
            MaterialString::TimePickerPM => Some("ПП"),
            MaterialString::TimePickerHour => Some("Година"),
            MaterialString::TimePickerMinute => Some("Хвилина"),
            MaterialString::TimePickerHourError => Some("Укажіть від 1 до 12 год"),
            MaterialString::TimePickerMinuteError => Some("Укажіть від 0 до 59 хв"),
            MaterialString::TimePickerToggleKeyboard => Some("Перейти в режим введення тексту"),
            MaterialString::TimePickerToggleTouch => Some("Перейти в режим годинника"),
            MaterialString::TimePickerHourSelection => Some("Вибрати годину"),
            MaterialString::TimePickerMinuteSelection => Some("Вибрати хвилини"),
            MaterialString::NavigationMenu => Some("Меню навігації"),
            MaterialString::CloseDrawer => Some("Закрити меню навігації"),
            MaterialString::WideNavigationRailPaneTitle => Some("Панель навігації"),
            MaterialString::CloseSheet => Some("Закрити аркуш"),
            MaterialString::BottomSheetPaneTitle => Some("Нижній екран"),
            MaterialString::BottomSheetDragHandleDescription => Some("Маркер переміщення"),
            MaterialString::Dialog => Some("Вікно"),
            MaterialString::DefaultErrorMessage => Some("Введено недійсні дані"),
            MaterialString::MenuCollapsed => Some("Згорнуто"),
            MaterialString::MenuExpanded => Some("Розгорнуто"),
            MaterialString::ToggleDropdownMenu => Some("Згорнути або розгорнути спадне меню"),
            MaterialString::SnackbarDismiss => Some("Закрити"),
            MaterialString::SnackbarPaneTitle => Some("Сповіщення"),
            MaterialString::SearchBarSearch => Some("Пошук"),
            MaterialString::SuggestionsAvailable => Some("Підказки внизу"),
            MaterialString::TimePickerToggleScroll => Some("Перейти в режим прокручування"),
            MaterialString::DatePickerTodayDescription => Some("Сьогодні"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Показувати засіб вибору року"),
            _ => None,
        },
        "vi" => match id {
            MaterialString::DatePickerTitle => Some("Chọn ngày"),
            MaterialString::DateInputTitle => Some("Chọn ngày"),
            MaterialString::DatePickerHeadline => Some("Ngày đã chọn"),
            MaterialString::DateInputHeadline => Some("Ngày đã nhập"),
            MaterialString::DateRangePickerTitle => Some("Chọn ngày"),
            MaterialString::DateRangeInputTitle => Some("Nhập ngày"),
            MaterialString::DatePickerSwitchToNextMonth => Some("Chuyển sang tháng tiếp theo"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("Chuyển về tháng trước"),
            MaterialString::DatePickerSwitchToYearSelection => Some("Kích hoạt để thay đổi năm"),
            MaterialString::DatePickerSwitchToDaySelection => {
                Some("Kích hoạt để thay đổi ngày và tháng")
            }
            MaterialString::DatePickerNavigateToYearDescription => Some("Chuyển đến năm %1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("Chuyển sang chế độ nhập lịch"),
            MaterialString::DatePickerSwitchToInputMode => Some("Chuyển sang chế độ nhập văn bản"),
            MaterialString::TimePickerDialogTitle => Some("Chọn thời gian"),
            MaterialString::TimeInputDialogTitle => Some("Nhập thời gian"),
            MaterialString::TimePickerAM => Some("SA"),
            MaterialString::TimePickerPM => Some("CH"),
            MaterialString::TimePickerHour => Some("Giờ"),
            MaterialString::TimePickerMinute => Some("Phút"),
            MaterialString::TimePickerHourError => Some("Số giờ phải từ 1 đến 12"),
            MaterialString::TimePickerMinuteError => Some("Số phút phải từ 0 đến 59"),
            MaterialString::TimePickerToggleKeyboard => Some("Chuyển sang chế độ nhập văn bản"),
            MaterialString::TimePickerToggleTouch => Some("Chuyển sang chế độ đồng hồ"),
            MaterialString::TimePickerHourSelection => Some("Chọn giờ"),
            MaterialString::TimePickerMinuteSelection => Some("Chọn phút"),
            MaterialString::NavigationMenu => Some("Trình đơn điều hướng"),
            MaterialString::CloseDrawer => Some("Đóng trình đơn điều hướng"),
            MaterialString::WideNavigationRailPaneTitle => Some("Dải điều hướng"),
            MaterialString::CloseSheet => Some("Đóng trang tính"),
            MaterialString::BottomSheetPaneTitle => Some("Bảng dưới cùng"),
            MaterialString::BottomSheetDragHandleDescription => Some("Nút kéo"),
            MaterialString::Dialog => Some("Hộp thoại"),
            MaterialString::DefaultErrorMessage => Some("Giá trị nhập không hợp lệ"),
            MaterialString::MenuCollapsed => Some("Đã thu gọn"),
            MaterialString::MenuExpanded => Some("Đã mở rộng"),
            MaterialString::ToggleDropdownMenu => Some("Bật/tắt trình đơn thả xuống"),
            MaterialString::SnackbarDismiss => Some("Đóng"),
            MaterialString::SnackbarPaneTitle => Some("Cảnh báo"),
            MaterialString::SearchBarSearch => Some("Tìm kiếm"),
            MaterialString::SuggestionsAvailable => Some("Các đề xuất ở bên dưới"),
            MaterialString::TimePickerToggleScroll => Some("Chuyển sang chế độ cuộn"),
            MaterialString::DatePickerTodayDescription => Some("Hôm nay"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("Bộ chọn năm hiển thị"),
            _ => None,
        },
        "zh" => match id {
            MaterialString::DatePickerTitle => Some("选择日期"),
            MaterialString::DateInputTitle => Some("选择日期"),
            MaterialString::DatePickerHeadline => Some("选定的日期"),
            MaterialString::DateInputHeadline => Some("输入的日期"),
            MaterialString::DateRangePickerTitle => Some("选择日期"),
            MaterialString::DateRangeInputTitle => Some("输入日期"),
            MaterialString::DatePickerSwitchToNextMonth => Some("转到下个月"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("转到上个月"),
            MaterialString::DatePickerSwitchToYearSelection => Some("激活即可更改年份"),
            MaterialString::DatePickerSwitchToDaySelection => Some("激活即可更改月份和日期"),
            MaterialString::DatePickerNavigateToYearDescription => Some("切换到年份：%1$s"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("切换到日历输入模式"),
            MaterialString::DatePickerSwitchToInputMode => Some("切换到文本字段输入模式"),
            MaterialString::TimePickerDialogTitle => Some("选择时间"),
            MaterialString::TimeInputDialogTitle => Some("输入时间"),
            MaterialString::TimePickerAM => Some("上午"),
            MaterialString::TimePickerPM => Some("下午"),
            MaterialString::TimePickerHour => Some("小时"),
            MaterialString::TimePickerMinute => Some("分钟"),
            MaterialString::TimePickerHourError => Some("小时值必须介于 1 到 12 间"),
            MaterialString::TimePickerMinuteError => Some("分钟值必须介于 0 到 59 间"),
            MaterialString::TimePickerToggleKeyboard => Some("切换到文字输入模式"),
            MaterialString::TimePickerToggleTouch => Some("切换到时钟模式"),
            MaterialString::TimePickerHourSelection => Some("选择小时"),
            MaterialString::TimePickerMinuteSelection => Some("选择分钟"),
            MaterialString::NavigationMenu => Some("导航菜单"),
            MaterialString::CloseDrawer => Some("关闭导航菜单"),
            MaterialString::WideNavigationRailPaneTitle => Some("侧边导航栏"),
            MaterialString::CloseSheet => Some("关闭工作表"),
            MaterialString::BottomSheetPaneTitle => Some("底部动作条"),
            MaterialString::BottomSheetDragHandleDescription => Some("拖动手柄"),
            MaterialString::Dialog => Some("对话框"),
            MaterialString::DefaultErrorMessage => Some("输入无效"),
            MaterialString::MenuCollapsed => Some("已收起"),
            MaterialString::MenuExpanded => Some("已展开"),
            MaterialString::ToggleDropdownMenu => Some("展开/收起下拉菜单"),
            MaterialString::SnackbarDismiss => Some("关闭"),
            MaterialString::SnackbarPaneTitle => Some("提醒"),
            MaterialString::SearchBarSearch => Some("搜索"),
            MaterialString::SuggestionsAvailable => Some("以下是搜索建议"),
            MaterialString::TimePickerToggleScroll => Some("切换到滚动模式"),
            MaterialString::DatePickerTodayDescription => Some("今天"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("年份选择器可见"),
            _ => None,
        },
        "zh-TW" => match id {
            MaterialString::DatePickerTitle => Some("選取日期"),
            MaterialString::DateInputTitle => Some("選取日期"),
            MaterialString::DatePickerHeadline => Some("所選日期"),
            MaterialString::DateInputHeadline => Some("輸入的日期"),
            MaterialString::DateRangePickerTitle => Some("選取日期"),
            MaterialString::DateRangeInputTitle => Some("輸入日期"),
            MaterialString::DatePickerSwitchToNextMonth => Some("改成下個月"),
            MaterialString::DatePickerSwitchToPreviousMonth => Some("改成上個月"),
            MaterialString::DatePickerSwitchToYearSelection => Some("啟用即可變更年份"),
            MaterialString::DatePickerSwitchToDaySelection => Some("啟用即可變更月份和日期"),
            MaterialString::DatePickerNavigateToYearDescription => Some("前往 %1$s 年"),
            MaterialString::DatePickerSwitchToCalendarMode => Some("切換至日曆輸入模式"),
            MaterialString::DatePickerSwitchToInputMode => Some("切換至文字輸入模式"),
            MaterialString::TimePickerDialogTitle => Some("選取時間"),
            MaterialString::TimeInputDialogTitle => Some("輸入時間"),
            MaterialString::TimePickerAM => Some("上午"),
            MaterialString::TimePickerPM => Some("下午"),
            MaterialString::TimePickerHour => Some("小時"),
            MaterialString::TimePickerMinute => Some("分鐘"),
            MaterialString::TimePickerHourError => Some("小時值須介於 1 至 12 之間"),
            MaterialString::TimePickerMinuteError => Some("分鐘值須介於 0 至 59 之間"),
            MaterialString::TimePickerToggleKeyboard => Some("切換到文字輸入模式"),
            MaterialString::TimePickerToggleTouch => Some("切換到時鐘模式"),
            MaterialString::TimePickerHourSelection => Some("選取小時"),
            MaterialString::TimePickerMinuteSelection => Some("選取分鐘數"),
            MaterialString::NavigationMenu => Some("導覽選單"),
            MaterialString::CloseDrawer => Some("關閉導覽選單"),
            MaterialString::WideNavigationRailPaneTitle => Some("導覽邊欄"),
            MaterialString::CloseSheet => Some("關閉功能表"),
            MaterialString::BottomSheetPaneTitle => Some("底部功能表"),
            MaterialString::BottomSheetDragHandleDescription => Some("拖曳控點"),
            MaterialString::Dialog => Some("對話方塊"),
            MaterialString::DefaultErrorMessage => Some("輸入內容無效"),
            MaterialString::MenuCollapsed => Some("已收合"),
            MaterialString::MenuExpanded => Some("已展開"),
            MaterialString::ToggleDropdownMenu => Some("切換鈕下拉式選單"),
            MaterialString::SnackbarDismiss => Some("關閉"),
            MaterialString::SnackbarPaneTitle => Some("快訊"),
            MaterialString::SearchBarSearch => Some("搜尋"),
            MaterialString::SuggestionsAvailable => Some("建議如下"),
            MaterialString::TimePickerToggleScroll => Some("切換到捲動模式"),
            MaterialString::DatePickerTodayDescription => Some("今天"),
            MaterialString::DatePickerYearPickerPaneTitle => Some("顯示年份挑選器"),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn get(id: MaterialString) -> String {
    let tag = locale();
    localized(tag.language(), id)
        .or_else(|| localized(tag.as_str(), id))
        .or_else(|| localized("en", id))
        .map(str::to_string)
        .unwrap_or_default()
}

pub(crate) fn get_with_arg(id: MaterialString, arg: &str) -> String {
    get(id)
        .replace("%1$s", arg)
        .replace("%1$d", arg)
        .replace("%s", arg)
        .replace("%d", arg)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LocaleDateData {
    pub months_long: [&'static str; 12],
    pub months_short: [&'static str; 12],
    pub weekdays_short: [&'static str; 7],
    pub weekdays_narrow: [&'static str; 7],
    pub first_day_of_week: u8,
    pub am: &'static str,
    pub pm: &'static str,
    pub headline_template: &'static str,
    pub digits: &'static str,
}

static DATA_AR: LocaleDateData = LocaleDateData {
    months_long: [
        "يناير",
        "فبراير",
        "مارس",
        "أبريل",
        "مايو",
        "يونيو",
        "يوليو",
        "أغسطس",
        "سبتمبر",
        "أكتوبر",
        "نوفمبر",
        "ديسمبر",
    ],
    months_short: [
        "يناير",
        "فبراير",
        "مارس",
        "أبريل",
        "مايو",
        "يونيو",
        "يوليو",
        "أغسطس",
        "سبتمبر",
        "أكتوبر",
        "نوفمبر",
        "ديسمبر",
    ],
    weekdays_short: [
        "الاثنين",
        "الثلاثاء",
        "الأربعاء",
        "الخميس",
        "الجمعة",
        "السبت",
        "الأحد",
    ],
    weekdays_narrow: ["ن", "ث", "ر", "خ", "ج", "س", "ح"],
    first_day_of_week: 5,
    am: "فجرًا",
    pm: "بعد الظهر",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_CS: LocaleDateData = LocaleDateData {
    months_long: [
        "leden",
        "únor",
        "březen",
        "duben",
        "květen",
        "červen",
        "červenec",
        "srpen",
        "září",
        "říjen",
        "listopad",
        "prosinec",
    ],
    months_short: [
        "led", "úno", "bře", "dub", "kvě", "čvn", "čvc", "srp", "zář", "říj", "lis", "pro",
    ],
    weekdays_short: ["po", "út", "st", "čt", "pá", "so", "ne"],
    weekdays_narrow: ["P", "Ú", "S", "Č", "P", "S", "N"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D}. {M}. {Y}",
    digits: "0123456789",
};

static DATA_DE: LocaleDateData = LocaleDateData {
    months_long: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    months_short: [
        "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
    ],
    weekdays_short: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    weekdays_narrow: ["M", "D", "M", "D", "F", "S", "S"],
    first_day_of_week: 0,
    am: "AM",
    pm: "Nachmittags",
    headline_template: "{D}. {M} {Y}",
    digits: "0123456789",
};

static DATA_EL: LocaleDateData = LocaleDateData {
    months_long: [
        "Ιανουαρίου",
        "Φεβρουαρίου",
        "Μαρτίου",
        "Απριλίου",
        "Μαΐου",
        "Ιουνίου",
        "Ιουλίου",
        "Αυγούστου",
        "Σεπτεμβρίου",
        "Οκτωβρίου",
        "Νοεμβρίου",
        "Δεκεμβρίου",
    ],
    months_short: [
        "Ιαν", "Φεβ", "Μαρ", "Απρ", "Μαΐ", "Ιουν", "Ιουλ", "Αυγ", "Σεπ", "Οκτ", "Νοε", "Δεκ",
    ],
    weekdays_short: ["Δευ", "Τρί", "Τετ", "Πέμ", "Παρ", "Σάβ", "Κυρ"],
    weekdays_narrow: ["Δ", "Τ", "Τ", "Π", "Π", "Σ", "Κ"],
    first_day_of_week: 0,
    am: "βράδυ",
    pm: "μεσημ.",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_EN: LocaleDateData = LocaleDateData {
    months_long: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    weekdays_short: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    weekdays_narrow: ["M", "T", "W", "T", "F", "S", "S"],
    first_day_of_week: 6,
    am: "in the morning",
    pm: "in the afternoon",
    headline_template: "{M} {D}, {Y}",
    digits: "0123456789",
};

static DATA_ES: LocaleDateData = LocaleDateData {
    months_long: [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ],
    months_short: [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ],
    weekdays_short: ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
    weekdays_narrow: ["L", "M", "X", "J", "V", "S", "D"],
    first_day_of_week: 0,
    am: "a. m.",
    pm: "p. m.",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_FA: LocaleDateData = LocaleDateData {
    months_long: [
        "دی",
        "بهمن",
        "اسفند",
        "فروردین",
        "اردیبهشت",
        "خرداد",
        "تیر",
        "مرداد",
        "شهریور",
        "مهر",
        "آبان",
        "آذر",
    ],
    months_short: [
        "دی",
        "بهمن",
        "اسفند",
        "فروردین",
        "اردیبهشت",
        "خرداد",
        "تیر",
        "مرداد",
        "شهریور",
        "مهر",
        "آبان",
        "آذر",
    ],
    weekdays_short: [
        "دوشنبه",
        "سه‌شنبه",
        "چهارشنبه",
        "پنجشنبه",
        "جمعه",
        "شنبه",
        "یکشنبه",
    ],
    weekdays_narrow: ["د", "س", "چ", "پ", "ج", "ش", "ی"],
    first_day_of_week: 5,
    am: "ق.ظ.",
    pm: "ب.ظ.",
    headline_template: "{D} {M} {Y}",
    digits: "۰۱۲۳۴۵۶۷۸۹",
};

static DATA_FI: LocaleDateData = LocaleDateData {
    months_long: [
        "tammikuu",
        "helmikuu",
        "maaliskuu",
        "huhtikuu",
        "toukokuu",
        "kesäkuu",
        "heinäkuu",
        "elokuu",
        "syyskuu",
        "lokakuu",
        "marraskuu",
        "joulukuu",
    ],
    months_short: [
        "tammi", "helmi", "maalis", "huhti", "touko", "kesä", "heinä", "elo", "syys", "loka",
        "marras", "joulu",
    ],
    weekdays_short: ["ma", "ti", "ke", "to", "pe", "la", "su"],
    weekdays_narrow: ["M", "T", "K", "T", "P", "L", "S"],
    first_day_of_week: 0,
    am: "AP",
    pm: "IP",
    headline_template: "{D}.{M}.{Y}",
    digits: "0123456789",
};

static DATA_FR: LocaleDateData = LocaleDateData {
    months_long: [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    months_short: [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
    weekdays_short: ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
    weekdays_narrow: ["L", "M", "M", "J", "V", "S", "D"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_HE: LocaleDateData = LocaleDateData {
    months_long: [
        "ינואר",
        "פברואר",
        "מרץ",
        "אפריל",
        "מאי",
        "יוני",
        "יולי",
        "אוגוסט",
        "ספטמבר",
        "אוקטובר",
        "נובמבר",
        "דצמבר",
    ],
    months_short: [
        "ינו׳", "פבר׳", "מרץ", "אפר׳", "מאי", "יוני", "יולי", "אוג׳", "ספט׳", "אוק׳", "נוב׳",
        "דצמ׳",
    ],
    weekdays_short: [
        "יום ב׳",
        "יום ג׳",
        "יום ד׳",
        "יום ה׳",
        "יום ו׳",
        "שבת",
        "יום א׳",
    ],
    weekdays_narrow: ["ב׳", "ג׳", "ד׳", "ה׳", "ו׳", "ש׳", "א׳"],
    first_day_of_week: 6,
    am: "AM",
    pm: "PM",
    headline_template: "{D} ב{M} {Y}",
    digits: "0123456789",
};

static DATA_HR: LocaleDateData = LocaleDateData {
    months_long: [
        "siječanj",
        "veljača",
        "ožujak",
        "travanj",
        "svibanj",
        "lipanj",
        "srpanj",
        "kolovoz",
        "rujan",
        "listopad",
        "studeni",
        "prosinac",
    ],
    months_short: [
        "sij", "velj", "ožu", "tra", "svi", "lip", "srp", "kol", "ruj", "lis", "stu", "pro",
    ],
    weekdays_short: ["pon", "uto", "sri", "čet", "pet", "sub", "ned"],
    weekdays_narrow: ["p", "u", "s", "č", "p", "s", "n"],
    first_day_of_week: 0,
    am: "Prijepodne",
    pm: "Poslijepodne",
    headline_template: "{D}. {M} {Y}.",
    digits: "0123456789",
};

static DATA_HU: LocaleDateData = LocaleDateData {
    months_long: [
        "január",
        "február",
        "március",
        "április",
        "május",
        "június",
        "július",
        "augusztus",
        "szeptember",
        "október",
        "november",
        "december",
    ],
    months_short: [
        "jan.", "febr.", "márc.", "ápr.", "máj.", "jún.", "júl.", "aug.", "szept.", "okt.", "nov.",
        "dec.",
    ],
    weekdays_short: ["H", "K", "Sze", "Cs", "P", "Szo", "V"],
    weekdays_narrow: ["H", "K", "Sz", "Cs", "P", "Sz", "V"],
    first_day_of_week: 0,
    am: "de.",
    pm: "du.",
    headline_template: "{Y}. {M} {D}.",
    digits: "0123456789",
};

static DATA_ID: LocaleDateData = LocaleDateData {
    months_long: [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ],
    weekdays_short: ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"],
    weekdays_narrow: ["S", "S", "R", "K", "J", "S", "M"],
    first_day_of_week: 6,
    am: "AM",
    pm: "PM",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_IT: LocaleDateData = LocaleDateData {
    months_long: [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ],
    months_short: [
        "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
    ],
    weekdays_short: ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
    weekdays_narrow: ["L", "M", "M", "G", "V", "S", "D"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_IW: LocaleDateData = LocaleDateData {
    months_long: [
        "ינואר",
        "פברואר",
        "מרץ",
        "אפריל",
        "מאי",
        "יוני",
        "יולי",
        "אוגוסט",
        "ספטמבר",
        "אוקטובר",
        "נובמבר",
        "דצמבר",
    ],
    months_short: [
        "ינו׳", "פבר׳", "מרץ", "אפר׳", "מאי", "יוני", "יולי", "אוג׳", "ספט׳", "אוק׳", "נוב׳",
        "דצמ׳",
    ],
    weekdays_short: [
        "יום ב׳",
        "יום ג׳",
        "יום ד׳",
        "יום ה׳",
        "יום ו׳",
        "שבת",
        "יום א׳",
    ],
    weekdays_narrow: ["ב׳", "ג׳", "ד׳", "ה׳", "ו׳", "ש׳", "א׳"],
    first_day_of_week: 6,
    am: "AM",
    pm: "PM",
    headline_template: "{D} ב{M} {Y}",
    digits: "0123456789",
};

static DATA_JA: LocaleDateData = LocaleDateData {
    months_long: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    weekdays_short: ["月", "火", "水", "木", "金", "土", "日"],
    weekdays_narrow: ["月", "火", "水", "木", "金", "土", "日"],
    first_day_of_week: 6,
    am: "AM",
    pm: "PM",
    headline_template: "{Y}年{M}月{D}日",
    digits: "0123456789",
};

static DATA_KO: LocaleDateData = LocaleDateData {
    months_long: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    months_short: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    weekdays_short: ["월", "화", "수", "목", "금", "토", "일"],
    weekdays_narrow: ["월", "화", "수", "목", "금", "토", "일"],
    first_day_of_week: 6,
    am: "아침",
    pm: "오후",
    headline_template: "{Y}년 {M} {D}일",
    digits: "0123456789",
};

static DATA_NL: LocaleDateData = LocaleDateData {
    months_long: [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    months_short: [
        "jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    weekdays_short: ["ma", "di", "wo", "do", "vr", "za", "zo"],
    weekdays_narrow: ["M", "D", "W", "D", "V", "Z", "Z"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_PL: LocaleDateData = LocaleDateData {
    months_long: [
        "styczeń",
        "luty",
        "marzec",
        "kwiecień",
        "maj",
        "czerwiec",
        "lipiec",
        "sierpień",
        "wrzesień",
        "październik",
        "listopad",
        "grudzień",
    ],
    months_short: [
        "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
    ],
    weekdays_short: ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."],
    weekdays_narrow: ["P", "W", "Ś", "C", "P", "S", "N"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_PT: LocaleDateData = LocaleDateData {
    months_long: [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ],
    months_short: [
        "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.",
        "dez.",
    ],
    weekdays_short: [
        "segunda", "terça", "quarta", "quinta", "sexta", "sábado", "domingo",
    ],
    weekdays_narrow: ["S", "T", "Q", "Q", "S", "S", "D"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D} de {M} de {Y}",
    digits: "0123456789",
};

static DATA_RU: LocaleDateData = LocaleDateData {
    months_long: [
        "январь",
        "февраль",
        "март",
        "апрель",
        "май",
        "июнь",
        "июль",
        "август",
        "сентябрь",
        "октябрь",
        "ноябрь",
        "декабрь",
    ],
    months_short: [
        "янв.",
        "февр.",
        "март",
        "апр.",
        "май",
        "июнь",
        "июль",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ],
    weekdays_short: ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
    weekdays_narrow: ["П", "В", "С", "Ч", "П", "С", "В"],
    first_day_of_week: 0,
    am: "AM",
    pm: "PM",
    headline_template: "{D} {M} {Y} г.",
    digits: "0123456789",
};

static DATA_SV: LocaleDateData = LocaleDateData {
    months_long: [
        "januari",
        "februari",
        "mars",
        "april",
        "maj",
        "juni",
        "juli",
        "augusti",
        "september",
        "oktober",
        "november",
        "december",
    ],
    months_short: [
        "jan.", "feb.", "mars", "apr.", "maj", "juni", "juli", "aug.", "sep.", "okt.", "nov.",
        "dec.",
    ],
    weekdays_short: ["mån", "tis", "ons", "tors", "fre", "lör", "sön"],
    weekdays_narrow: ["M", "T", "O", "T", "F", "L", "S"],
    first_day_of_week: 0,
    am: "FM",
    pm: "EM",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_TR: LocaleDateData = LocaleDateData {
    months_long: [
        "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim",
        "Kasım", "Aralık",
    ],
    months_short: [
        "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara",
    ],
    weekdays_short: ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
    weekdays_narrow: ["P", "S", "Ç", "P", "C", "C", "P"],
    first_day_of_week: 0,
    am: "ÖÖ",
    pm: "ÖS",
    headline_template: "{D} {M} {Y}",
    digits: "0123456789",
};

static DATA_UK: LocaleDateData = LocaleDateData {
    months_long: [
        "січень",
        "лютий",
        "березень",
        "квітень",
        "травень",
        "червень",
        "липень",
        "серпень",
        "вересень",
        "жовтень",
        "листопад",
        "грудень",
    ],
    months_short: [
        "січ.",
        "лют.",
        "бер.",
        "квіт.",
        "трав.",
        "черв.",
        "лип.",
        "серп.",
        "вер.",
        "жовт.",
        "лист.",
        "груд.",
    ],
    weekdays_short: ["пн", "вт", "ср", "чт", "пт", "сб", "нд"],
    weekdays_narrow: ["П", "В", "С", "Ч", "П", "С", "Н"],
    first_day_of_week: 0,
    am: "ДП",
    pm: "ПП",
    headline_template: "{D} {M} {Y} р.",
    digits: "0123456789",
};

static DATA_VI: LocaleDateData = LocaleDateData {
    months_long: [
        "Tháng 1",
        "Tháng 2",
        "Tháng 3",
        "Tháng 4",
        "Tháng 5",
        "Tháng 6",
        "Tháng 7",
        "Tháng 8",
        "Tháng 9",
        "Tháng 10",
        "Tháng 11",
        "Tháng 12",
    ],
    months_short: [
        "Tháng 1",
        "Tháng 2",
        "Tháng 3",
        "Tháng 4",
        "Tháng 5",
        "Tháng 6",
        "Tháng 7",
        "Tháng 8",
        "Tháng 9",
        "Tháng 10",
        "Tháng 11",
        "Tháng 12",
    ],
    weekdays_short: ["Thứ 2", "Thứ 3", "Thứ 4", "Thứ 5", "Thứ 6", "Thứ 7", "CN"],
    weekdays_narrow: ["T2", "T3", "T4", "T5", "T6", "T7", "CN"],
    first_day_of_week: 0,
    am: "SA",
    pm: "CH",
    headline_template: "{D} {M}, {Y}",
    digits: "0123456789",
};

static DATA_ZH: LocaleDateData = LocaleDateData {
    months_long: [
        "一月",
        "二月",
        "三月",
        "四月",
        "五月",
        "六月",
        "七月",
        "八月",
        "九月",
        "十月",
        "十一月",
        "十二月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    weekdays_short: ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
    weekdays_narrow: ["一", "二", "三", "四", "五", "六", "日"],
    first_day_of_week: 0,
    am: "上午",
    pm: "下午",
    headline_template: "{Y}年{M}月{D}日",
    digits: "0123456789",
};

static DATA_ZH_TW: LocaleDateData = LocaleDateData {
    months_long: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    weekdays_short: ["週一", "週二", "週三", "週四", "週五", "週六", "週日"],
    weekdays_narrow: ["一", "二", "三", "四", "五", "六", "日"],
    first_day_of_week: 6,
    am: "凌晨",
    pm: "下午",
    headline_template: "{Y}年{M}月{D}日",
    digits: "0123456789",
};

fn date_data_for(lang: &str) -> Option<&'static LocaleDateData> {
    match lang {
        "ar" => Some(&DATA_AR),
        "cs" => Some(&DATA_CS),
        "de" => Some(&DATA_DE),
        "el" => Some(&DATA_EL),
        "en" => Some(&DATA_EN),
        "es" => Some(&DATA_ES),
        "fa" => Some(&DATA_FA),
        "fi" => Some(&DATA_FI),
        "fr" => Some(&DATA_FR),
        "he" => Some(&DATA_HE),
        "hr" => Some(&DATA_HR),
        "hu" => Some(&DATA_HU),
        "id" => Some(&DATA_ID),
        "it" => Some(&DATA_IT),
        "iw" => Some(&DATA_IW),
        "ja" => Some(&DATA_JA),
        "ko" => Some(&DATA_KO),
        "nl" => Some(&DATA_NL),
        "pl" => Some(&DATA_PL),
        "pt" => Some(&DATA_PT),
        "ru" => Some(&DATA_RU),
        "sv" => Some(&DATA_SV),
        "tr" => Some(&DATA_TR),
        "uk" => Some(&DATA_UK),
        "vi" => Some(&DATA_VI),
        "zh" => Some(&DATA_ZH),
        "zh-TW" => Some(&DATA_ZH_TW),
        _ => None,
    }
}

pub(crate) fn date_data() -> &'static LocaleDateData {
    let tag = locale();
    date_data_for(tag.language())
        .or_else(|| date_data_for(tag.as_str()))
        .unwrap_or(&DATA_EN)
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let m = month as i64;
    let d = day as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub(crate) fn weekday_mon0(year: i32, month: u32, day: u32) -> usize {
    ((days_from_civil(year, month, day) + 3) % 7 + 7) as usize % 7
}

fn localized_digits(digits: &str, value: i32) -> String {
    let chars: Vec<char> = digits.chars().collect();
    if chars.len() != 10 {
        return value.to_string();
    }
    value
        .to_string()
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => chars[d as usize],
            None => c,
        })
        .collect()
}

pub(crate) fn format_headline(year: i32, month: u32, day: u32) -> String {
    let data = date_data();
    let month_name = data.months_short[(month.max(1).min(12) - 1) as usize];
    data.headline_template
        .replace("{M}", month_name)
        .replace("{D}", &localized_digits(data.digits, day as i32))
        .replace("{Y}", &localized_digits(data.digits, year))
}

pub(crate) fn weekday_headers(narrow: bool) -> Vec<&'static str> {
    let data = date_data();
    let names: &[&'static str; 7] = if narrow {
        &data.weekdays_narrow
    } else {
        &data.weekdays_short
    };
    (0..7)
        .map(|i| names[(data.first_day_of_week as usize + i) % 7])
        .collect()
}
