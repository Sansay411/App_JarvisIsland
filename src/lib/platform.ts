export function settingsPlatformCopy(userAgent = typeof navigator === "undefined" ? "" : navigator.userAgent) {
  const mac = /Macintosh|Mac OS X/i.test(userAgent);
  return {
    keyStoreLocation: mac ? "Связке ключей macOS" : "диспетчере учётных данных Windows",
    startup: mac ? "Вход при запуске macOS" : "Запускать вместе с Windows",
    localTts: mac ? "Supertonic / Piper" : "Supertonic / Piper / Windows",
    brainPathHint: mac
      ? "Полный путь, например /Users/me/Documents/Obsidian/Мозг"
      : "Полный путь, например C:\\Users\\me\\Documents\\Obsidian\\Мозг",
    brainPathPlaceholder: mac ? "/Users/…/Заметки" : "C:\\…\\Заметки",
    envVarExample: mac ? "$HOME" : "%USERPROFILE%",
    shortcutReservedKey: mac ? "Cmd" : "Win",
    primaryDiskLabel: mac ? "системный диск" : "диск C:",
  };
}
