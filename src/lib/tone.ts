export function tone(vy: boolean, formal: string, informal: string): string {
  return vy ? formal : informal;
}

const TASK_STATUS_LABELS: Record<string, string> = {
  completed: "Выполнено",
  failed: "Ошибка",
  running: "Выполняется",
  cancelled: "Остановлено",
};

export function taskStatusLabel(status: string): string {
  return TASK_STATUS_LABELS[status] ?? "Статус задачи";
}
