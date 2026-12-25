// Pure helpers and types for Settings → About (diagnostics, support links)
// and Memory → Recent Tasks error presentation.

export interface MonitorRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface MonitorInfo {
  id: number;
  name: string;
  primary: boolean;
  bounds: MonitorRect;
  workArea: MonitorRect;
  scale: number;
}

export interface DiagnosticsSnapshot {
  uptimeSecs: number;
  trackerHz: number;
  monitors: MonitorInfo[];
  workingSetMb: number;
}

export interface ExportLogsResult {
  path: string;
  files: number;
  bytes: number;
}

export const GITHUB_REPO_URL = "https://github.com/Sansay411/App_JarvisIsland";
export const GITHUB_DOCS_URL = `${GITHUB_REPO_URL}#readme`;
export const GITHUB_NEW_ISSUE_URL = `${GITHUB_REPO_URL}/issues/new`;

export const LONG_TASK_ERROR_CHARS = 140;

export function isLongTaskError(error: string): boolean {
  const trimmed = error.trim();
  return trimmed.length > LONG_TASK_ERROR_CHARS || trimmed.includes("\n");
}

export function formatUptime(secs: number): string {
  const total = Math.max(0, Math.floor(secs));
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const parts: string[] = [];
  if (days > 0) parts.push(`${days} д`);
  if (hours > 0) parts.push(`${hours} ч`);
  if (minutes > 0) parts.push(`${minutes} мин`);
  if (parts.length === 0 || (days === 0 && seconds > 0)) parts.push(`${seconds} с`);
  return parts.join(" ");
}

export function formatMonitor(m: MonitorInfo): string {
  const scalePct = Math.round(m.scale * 100);
  const primary = m.primary ? " (основной)" : "";
  return `${m.name || `#${m.id}`}${primary}: ${m.bounds.width}×${m.bounds.height} @ ${scalePct}%`;
}

export function formatDiagnosticsSummary(
  diag: DiagnosticsSnapshot,
  meta?: { appVersion?: string; osInfo?: string },
): string {
  const lines: string[] = [];
  if (meta?.appVersion) lines.push(`Версия Jarvis: ${meta.appVersion}`);
  if (meta?.osInfo) lines.push(`ОС: ${meta.osInfo}`);
  lines.push(`Время работы: ${formatUptime(diag.uptimeSecs)}`);
  lines.push(`Трекер острова: ${diag.trackerHz.toFixed(1)} Гц`);
  lines.push(`Память процесса: ${diag.workingSetMb.toFixed(1)} МБ`);
  if (diag.monitors.length > 0) {
    lines.push(`Мониторы (${diag.monitors.length}):`);
    for (const m of diag.monitors) {
      lines.push(`- ${formatMonitor(m)}`);
    }
  } else {
    lines.push("Мониторы: нет данных");
  }
  return lines.join("\n");
}

export function detectFallbackOsInfo(userAgent = typeof navigator === "undefined" ? "" : navigator.userAgent): string {
  if (/Windows/i.test(userAgent)) return "Windows";
  if (/Macintosh|Mac OS X/i.test(userAgent)) return "macOS";
  if (/Linux/i.test(userAgent)) return "Linux";
  return "Unknown OS";
}

export function buildIssueUrl({
  appVersion,
  osInfo,
  diagnostics,
}: {
  appVersion?: string;
  osInfo?: string;
  diagnostics?: DiagnosticsSnapshot | null;
}): string {
  const version = appVersion?.trim() || "unknown";
  const os = osInfo?.trim() || detectFallbackOsInfo();
  const bodyLines = [
    "### Описание проблемы",
    "<!-- Опишите, что произошло и как воспроизвести -->",
    "",
    "### Окружение",
    `- Версия Jarvis: \`${version}\``,
    `- ОС: \`${os}\``,
  ];
  if (diagnostics) {
    bodyLines.push(`- Время работы: \`${formatUptime(diagnostics.uptimeSecs)}\``);
    bodyLines.push(`- Трекер: \`${diagnostics.trackerHz.toFixed(1)} Гц\``);
    bodyLines.push(`- Память: \`${diagnostics.workingSetMb.toFixed(1)} МБ\``);
    bodyLines.push(`- Мониторы: \`${diagnostics.monitors.length}\``);
  }
  bodyLines.push(
    "",
    "### Логи",
    "<!-- При желании приложите очищенный ZIP из Настройки → Основное → О программе → Экспорт логов -->",
  );

  const params = new URLSearchParams({
    title: `[v${version}] `,
    body: bodyLines.join("\n"),
  });
  return `${GITHUB_NEW_ISSUE_URL}?${params.toString()}`;
}
