// Hands things from the shelf to the chat: files as attachments, texts and
// links as the request itself.

import { buildBatchChatPayload } from "../../lib/shelf";
import type { ShelfItem } from "../../lib/types";
import { useAgent } from "../../store/agent";
import { useIsland } from "../../store/island";

export function sendBatchToChat(items: readonly ShelfItem[]) {
  const { files, textPrompt } = buildBatchChatPayload(items);
  if (files.length === 0 && !textPrompt) return;
  const island = useIsland.getState();
  if (textPrompt) {
    island.set({ workspaceOpen: true });
    if (!useAgent.getState().activeTurn) {
      void useAgent.getState().send(
        textPrompt,
        files.map((f) => f.path),
      );
    } else if (files.length > 0) {
      island.addAttachments(files);
    }
  } else {
    island.addAttachments(files);
    island.set({ workspaceOpen: true });
  }
}
