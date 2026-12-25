export const LOCAL_TTS_ID = /^(supertonic-|piper-|windows:|sapi:)/;

/** A download event after which the best offline voice may be offered. */
export function offlineVoiceDownloadCompleted(
  progressId: string,
  state: string,
  offlinePackRequested: boolean,
): boolean {
  if (state !== "done") return false;
  return progressId === "supertonic-3" || (offlinePackRequested && progressId === "gigaam-v4");
}

/** Voice draft after the offline speech pack finishes downloading. */
export function offlineVoiceAfterPackDownload(
  model: string,
  currentVoice: string,
  supertonicVoice: string | undefined,
): string {
  if (!supertonicVoice) return currentVoice;
  if (!model.trim().toLowerCase().startsWith("jarvis-qwen")) return currentVoice;
  if (currentVoice.startsWith("supertonic-3:")) return currentVoice;
  return supertonicVoice;
}
