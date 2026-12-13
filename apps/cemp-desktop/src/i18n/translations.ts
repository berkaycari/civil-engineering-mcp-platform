export type AppLanguage = "tr" | "en";

export interface TranslationDict {
  nav: {
    home: string;
    tools: string;
    agents: string;
    settings: string;
  };
  topbar: {
    toolsUnit: string;
  };
  errors: {
    showDetails: string;
    hideDetails: string;
    dismiss: string;
  };
  home: {
    integrationsLabel: string;
    scanningIntegrations: string;
    integrationsUnavailable: string;
    noIntegrationResults: string;
    installationDetected: string;
    installationNotDetected: string;
    stateRunning: string;
    stateStarting: string;
    stateStopping: string;
    stateStopped: string;
    stateFailed: string;
    statusActive: string;
    statusStarting: string;
    statusStopping: string;
    statusStopped: string;
    statusFailed: string;
    startBtn: string;
    restartBtn: string;
    stopBtn: string;
    uptimeLabel: string;
    activeAgentsLabel: string;
    toolCallsLabel: string;
    toolCallsDetailBtn: string;
    toolCallsModalTitle: string;
    toolCallsTotalLabel: string;
    toolCallsSessionNote: string;
    toolCallsStdioNote: string;
    toolCallsEmpty: string;
    closeBtn: string;
    liveFeedLabel: string;
    noLogsYet: string;
  };
  tools: {
    title: string;
    liveBadge: string;
    offlineBadge: string;
    searchPlaceholder: string;
    catAll: string;
    catStructural: string;
    catCad: string;
    catExcel: string;
    catSchedule: string;
    catSystem: string;
    noMatches: string;
    requiredLabel: string;
    noneLabel: string;
    copyBtn: string;
    copiedBtn: string;
  };
  agents: {
    title: string;
    activeSuffix: string;
    scopeGlobal: string;
    scopeWorkspace: string;
    statusConnected: string;
    statusReload: string;
    statusConfigured: string;
    statusNotConfigured: string;
    statusNotInstalled: string;
    statusFailed: string;
    statusUnsupported: string;
    connectBtn: string;
    disconnectBtn: string;
    reloadBtn: string;
    codexHttp: string;
    codexHttpNotice: string;
    reloadingBtn: string;
    reloadSuccess: string;
    reloadFailed: string;
    workingBtn: string;
    mcpConfigTitle: string;
    copyBtn: string;
    copiedBtn: string;
    portLabel: string;
    configNote: string;
  };
  settings: {
    title: string;
    saveBtn: string;
    savingBtn: string;
    savedFeedback: string;
    emptyWorkspaceError: string;
    loading: string;
    workspaceTitle: string;
    workspaceWatched: string;
    browseBtn: string;
    modulesTitle: string;
    blenderAddonHint: string;
    revealBlenderAddon: string;
    languageTitle: string;
    languageLabel: string;
    serverSystemTitle: string;
    restartBtn: string;
    updatesBtn: string;
    checkingUpdates: string;
    upToDate: string;
    offlineUpdates: string;
    feedInaccessibleUpdates: string;
    logsBtn: string;
    configBtn: string;
    supportSummaryBtn: string;
    supportSummaryCopied: string;
  };
  confirm: {
    connectTitle: string;
    disconnectTitle: string;
    targetLabel: string;
    browseConfigPath: string;
    examplePathLabel: string;
    backupNotice: string;
    terminalNoticeTitle: string;
    terminalNoticeConnect: string;
    terminalNoticeDisconnect: string;
    cancelBtn: string;
    connectConfirmBtn: string;
    disconnectConfirmBtn: string;
  };
  update: {
    badge: string;
    title: string;
    serverStopNote: string;
    downloadingPct: string;
    downloadingGeneric: string;
    laterBtn: string;
    updateNowBtn: string;
  };
  unsaved: {
    title: string;
    body: string;
    saveLeaveBtn: string;
    discardBtn: string;
    stayBtn: string;
  };
}

const TR: TranslationDict = {
  nav: {
    home: "Ana Ekran",
    tools: "Araçlar",
    agents: "Ajanlar",
    settings: "Ayarlar",
  },
  topbar: {
    toolsUnit: "Araç",
  },
  errors: {
    showDetails: "Uyarı ayrıntılarını göster",
    hideDetails: "Uyarı ayrıntılarını gizle",
    dismiss: "Uyarıyı kapat",
  },
  home: {
    integrationsLabel: "Entegrasyonlar",
    scanningIntegrations: "Entegrasyonlar taranıyor…",
    integrationsUnavailable: "Entegrasyon taraması tamamlanamadı.",
    noIntegrationResults: "Entegrasyon sonucu bulunamadı.",
    installationDetected: "Kurulum bulundu",
    installationNotDetected: "Kurulum bulunamadı",
    stateRunning: "Çalışıyor",
    stateStarting: "Başlatılıyor",
    stateStopping: "Durduruluyor",
    stateStopped: "Durduruldu",
    stateFailed: "Hata",
    statusActive: "Sunucu Aktif",
    statusStarting: "Sunucu Başlatılıyor…",
    statusStopping: "Sunucu Durduruluyor…",
    statusStopped: "Sunucu Durduruldu",
    statusFailed: "Sunucu Hatası",
    startBtn: "Başlat",
    restartBtn: "Yeniden Başlat",
    stopBtn: "Durdur",
    uptimeLabel: "Çalışma Süresi",
    activeAgentsLabel: "Bağlı Ajanlar",
    toolCallsLabel: "Tool Çağrısı",
    toolCallsDetailBtn: "Detay",
    toolCallsModalTitle: "Oturum Tool Çağrıları",
    toolCallsTotalLabel: "Toplam Çağrı",
    toolCallsSessionNote: "CEMP Desktop’ın yönettiği HTTP sunucusundaki çağrıları gösterir. Sunucu durunca sıfırlanır.",
    toolCallsStdioNote: "CEMP masaüstü açıldığından beri yapılan yerel STDIO çağrıları. HTTP sunucusu kapalıyken de sayılır.",
    toolCallsEmpty: "Bu oturumda henüz tool çağrılmadı.",
    closeBtn: "Kapat",
    liveFeedLabel: "Canlı Akış",
    noLogsYet: "Henüz kayıt yok.",
  },
  tools: {
    title: "Araçlar",
    liveBadge: "Canlı",
    offlineBadge: "Çevrimdışı",
    searchPlaceholder: "Araç ara...",
    catAll: "Tümü",
    catStructural: "Statik",
    catCad: "CAD / DXF",
    catExcel: "Excel",
    catSchedule: "Çizelge",
    catSystem: "Sistem",
    noMatches: "Eşleşen araç bulunamadı.",
    requiredLabel: "zorunlu",
    noneLabel: "yok",
    copyBtn: "Kopyala",
    copiedBtn: "Kopyalandı",
  },
  agents: {
    title: "Bağlı Ajanlar",
    activeSuffix: "Aktif",
    scopeGlobal: "Global",
    scopeWorkspace: "Proje",
    statusConnected: "Canlı Oturum",
    statusReload: "Yeniden Başlatma Gerekli",
    statusConfigured: "Yapılandırıldı",
    statusNotConfigured: "Beklemede",
    statusNotInstalled: "Kurulu Değil",
    statusFailed: "Onarım Gerekli",
    statusUnsupported: "Desteklenmiyor",
    connectBtn: "Bağla",
    disconnectBtn: "Bağlantıyı Kes",
    reloadBtn: "Yenile",
    codexHttp: "HTTP kullan",
    codexHttpNotice: "OpenAI Codex · Masaüstü çalışma klasörünü kullan ve doğrulanmış HTTP bağlantısından sonra cemp_local STDIO kaydını devre dışı bırak",
    reloadingBtn: "Yenileniyor…",
    reloadSuccess: "Yenilendi",
    reloadFailed: "Yenileme başarısız",
    workingBtn: "İşleniyor…",
    mcpConfigTitle: "MCP Konfigürasyonu",
    copyBtn: "Kopyala",
    copiedBtn: "Kopyalandı!",
    portLabel: "Port",
    configNote: "Diğer AI ajanları için bu JSON bloğunu kullanabilirsiniz.",
  },
  settings: {
    title: "Ayarlar",
    saveBtn: "Kaydet",
    savingBtn: "Kaydediliyor…",
    savedFeedback: "Kaydedildi",
    emptyWorkspaceError: "Çalışma klasörü boş olamaz.",
    loading: "Ayarlar yükleniyor…",
    workspaceTitle: "Çalışma Klasörü",
    workspaceWatched: "İzlendi",
    browseBtn: "Gözat",
    modulesTitle: "Modüller",
    blenderAddonHint: "Blender’da Diskten Kur ile eklentiyi etkinleştir.",
    revealBlenderAddon: "Blender eklentisini göster",
    languageTitle: "Dil",
    languageLabel: "Uygulama Dili",
    serverSystemTitle: "Sunucu & Sistem",
    restartBtn: "Yeniden Başlat",
    updatesBtn: "Güncellemeler",
    checkingUpdates: "Kontrol ediliyor…",
    upToDate: "Sürüm güncel",
    offlineUpdates: "Güncelleme kaynağına erişilemedi",
    feedInaccessibleUpdates: "Yayın akışına erişilemedi (özel depo/yetki gerekli); yetkili kurulumu proje sahibinden edinin.",
    logsBtn: "Günlükler",
    configBtn: "Yapılandırma",
    supportSummaryBtn: "Destek Özeti Kopyala",
    supportSummaryCopied: "Özet panoya kopyalandı",
  },
  confirm: {
    connectTitle: "CEMP Bağlantısını Kur",
    disconnectTitle: "CEMP Bağlantısını Kaldır",
    targetLabel: "Hedef Dosya",
    browseConfigPath: "Yapılandırma dosyası seç",
    examplePathLabel: "Örnek yol",
    backupNotice: "Diğer MCP sunucuları korunur; değişiklik öncesi otomatik yedek alınır.",
    terminalNoticeTitle: "İşlem Bilgilendirmesi",
    terminalNoticeConnect:
      "Bu işlem sırasında gerekirse kısa süreli bir terminal/CLI işlemi veya yapılandırma güncellemesi yapılacaktır. Endişelenmeyin — yalnızca güvenli CEMP MCP sunucu kaydı eklenecektir.",
    terminalNoticeDisconnect:
      "Endişelenmeyin — yalnızca CEMP MCP kaydı güvenli şekilde kaldırılacak, diğer ayarlarınıza dokunulmayacaktır.",
    cancelBtn: "İptal",
    connectConfirmBtn: "Onayla ve Bağla",
    disconnectConfirmBtn: "Bağlantıyı Kes",
  },
  update: {
    badge: "Yeni Sürüm Hazır",
    title: "Güncelleme Mevcut",
    serverStopNote: "Güncelleme sırasında sunucu geçici olarak durdurulacaktır.",
    downloadingPct: "İndiriliyor…",
    downloadingGeneric: "Güncelleme paketi indiriliyor…",
    laterBtn: "Daha Sonra",
    updateNowBtn: "Şimdi Güncelle",
  },
  unsaved: {
    title: "Kaydedilmemiş değişiklikler var",
    body: "Ayarlarda yaptığınız değişiklikler henüz kaydedilmedi. Ne yapmak istersiniz?",
    saveLeaveBtn: "Kaydet ve Çık",
    discardBtn: "Vazgeç ve Çık",
    stayBtn: "Ayarlarda Kal",
  },
};

const EN: TranslationDict = {
  nav: {
    home: "Home",
    tools: "Tools",
    agents: "Agents",
    settings: "Settings",
  },
  topbar: {
    toolsUnit: "Tools",
  },
  errors: {
    showDetails: "Show warning details",
    hideDetails: "Hide warning details",
    dismiss: "Dismiss warning",
  },
  home: {
    integrationsLabel: "Integrations",
    scanningIntegrations: "Scanning integrations…",
    integrationsUnavailable: "Integration scan failed.",
    noIntegrationResults: "No integration results.",
    installationDetected: "Installation detected",
    installationNotDetected: "Installation not detected",
    stateRunning: "Running",
    stateStarting: "Starting",
    stateStopping: "Stopping",
    stateStopped: "Stopped",
    stateFailed: "Failed",
    statusActive: "Server Active",
    statusStarting: "Starting Server…",
    statusStopping: "Stopping Server…",
    statusStopped: "Server Stopped",
    statusFailed: "Server Error",
    startBtn: "Start",
    restartBtn: "Restart",
    stopBtn: "Stop",
    uptimeLabel: "Uptime",
    activeAgentsLabel: "Active Agents",
    toolCallsLabel: "Tool Calls",
    toolCallsDetailBtn: "Details",
    toolCallsModalTitle: "Session Tool Calls",
    toolCallsTotalLabel: "Total Calls",
    toolCallsSessionNote: "Counts calls to the HTTP server managed by CEMP Desktop. Resets when the server stops.",
    toolCallsStdioNote: "Local STDIO calls since CEMP Desktop opened. Calls still count while the HTTP server is stopped.",
    toolCallsEmpty: "No tools have been called in this session yet.",
    closeBtn: "Close",
    liveFeedLabel: "Live Feed",
    noLogsYet: "No recent events.",
  },
  tools: {
    title: "Tools",
    liveBadge: "Live",
    offlineBadge: "Offline",
    searchPlaceholder: "Search tools...",
    catAll: "All",
    catStructural: "Structural",
    catCad: "CAD / DXF",
    catExcel: "Excel",
    catSchedule: "Schedule",
    catSystem: "System",
    noMatches: "No matching tools found.",
    requiredLabel: "required",
    noneLabel: "none",
    copyBtn: "Copy",
    copiedBtn: "Copied",
  },
  agents: {
    title: "Connected Agents",
    activeSuffix: "Active",
    scopeGlobal: "Global",
    scopeWorkspace: "Workspace",
    statusConnected: "Live Session",
    statusReload: "Reload Needed",
    statusConfigured: "Configured",
    statusNotConfigured: "Standby",
    statusNotInstalled: "Not Installed",
    statusFailed: "Needs Repair",
    statusUnsupported: "Unsupported",
    connectBtn: "Connect",
    disconnectBtn: "Disconnect",
    reloadBtn: "Reload",
    codexHttp: "Use HTTP",
    codexHttpNotice: "OpenAI Codex · Use the desktop workspace and disable cemp_local STDIO after verifying the HTTP session",
    reloadingBtn: "Reloading…",
    reloadSuccess: "Refreshed",
    reloadFailed: "Reload failed",
    workingBtn: "Working…",
    mcpConfigTitle: "MCP Configuration",
    copyBtn: "Copy",
    copiedBtn: "Copied!",
    portLabel: "Port",
    configNote: "Use this JSON block for any other MCP-compatible agent.",
  },
  settings: {
    title: "Settings",
    saveBtn: "Save",
    savingBtn: "Saving…",
    savedFeedback: "Saved",
    emptyWorkspaceError: "Workspace path cannot be empty.",
    loading: "Loading settings…",
    workspaceTitle: "Workspace Folder",
    workspaceWatched: "Active",
    browseBtn: "Browse",
    modulesTitle: "Modules",
    blenderAddonHint: "Enable the add-on in Blender using Install from Disk.",
    revealBlenderAddon: "Show Blender add-on",
    languageTitle: "Language",
    languageLabel: "App Language",
    serverSystemTitle: "Server & System",
    restartBtn: "Restart",
    updatesBtn: "Updates",
    checkingUpdates: "Checking…",
    upToDate: "Up to date",
    offlineUpdates: "Update source unavailable",
    feedInaccessibleUpdates: "Update feed inaccessible (private release); obtain the verified installer from the project owner.",
    logsBtn: "Logs",
    configBtn: "Config",
    supportSummaryBtn: "Copy Support Summary",
    supportSummaryCopied: "Copied redacted summary",
  },
  confirm: {
    connectTitle: "Connect CEMP MCP",
    disconnectTitle: "Disconnect CEMP MCP",
    targetLabel: "Target File",
    browseConfigPath: "Browse config file",
    examplePathLabel: "Example path",
    backupNotice: "Unrelated MCP servers are preserved; an automatic backup is created first.",
    terminalNoticeTitle: "Action Notice",
    terminalNoticeConnect:
      "A brief terminal/CLI step or config file update may run during setup. Don't worry — only the safe CEMP MCP server entry will be added.",
    terminalNoticeDisconnect:
      "Don't worry — only the CEMP MCP entry will be safely removed; your other settings remain untouched.",
    cancelBtn: "Cancel",
    connectConfirmBtn: "Confirm & Connect",
    disconnectConfirmBtn: "Disconnect",
  },
  update: {
    badge: "Release Available",
    title: "Update Available",
    serverStopNote: "The server will stop temporarily during the update.",
    downloadingPct: "Downloading…",
    downloadingGeneric: "Downloading update package…",
    laterBtn: "Later",
    updateNowBtn: "Update Now",
  },
  unsaved: {
    title: "You have unsaved changes",
    body: "Your changes in Settings have not been saved yet. What would you like to do?",
    saveLeaveBtn: "Save & Leave",
    discardBtn: "Discard & Leave",
    stayBtn: "Stay in Settings",
  },
};

export function resolveLanguage(raw?: string | null): AppLanguage {
  return raw === "tr" ? "tr" : "en";
}

export function getTranslations(lang: AppLanguage): TranslationDict {
  return lang === "tr" ? TR : EN;
}
