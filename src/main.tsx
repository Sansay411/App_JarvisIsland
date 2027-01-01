import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/onest";
import "@fontsource-variable/jetbrains-mono";
import "./styles/tokens.css";
import "./styles/base.css";
import { LiveAnnouncer } from "./ui/LiveAnnouncer";
import { WindowErrorBoundary } from "./ui/WindowErrorBoundary";

const label = getCurrentWebviewWindow().label;
const root = createRoot(document.getElementById("root")!);

if (label === "areapick") {
  const AreaPick = lazy(() => import("./areapick/AreaPickApp"));
  document.body.classList.add("areapick-window");
  root.render(
    <StrictMode>
      <LiveAnnouncer />
      <WindowErrorBoundary windowLabel="areapick" variant="compact">
        <Suspense fallback={null}>
          <AreaPick />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else if (label === "overlay") {
  const Overlay = lazy(() => import("./overlay/OverlayApp"));
  document.body.classList.add("overlay-window");
  root.render(
    <StrictMode>
      <LiveAnnouncer />
      <WindowErrorBoundary windowLabel="overlay" variant="compact">
        <Suspense fallback={null}>
          <Overlay />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else if (label === "reset") {
  const Reset = lazy(() => import("./mentor/ResetApp"));
  document.body.classList.add("reset-window");
  root.render(
    <StrictMode>
      <LiveAnnouncer />
      <WindowErrorBoundary windowLabel="reset" variant="standard">
        <Suspense fallback={null}>
          <Reset />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else if (label === "planner") {
  const Planner = lazy(() => import("./planner/PlannerApp"));
  document.body.classList.add("planner-window");
  root.render(
    <StrictMode>
      <LiveAnnouncer />
      <WindowErrorBoundary windowLabel="planner" variant="standard">
        <Suspense fallback={null}>
          <Planner />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else if (label === "welcome") {
  const Welcome = lazy(() => import("./welcome/WelcomeApp"));
  document.body.classList.add("welcome-window");
  root.render(
    <StrictMode>
      <LiveAnnouncer />
      <WindowErrorBoundary windowLabel="welcome" variant="standard">
        <Suspense fallback={null}>
          <Welcome />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else if (label === "settings") {
  const Settings = lazy(() => import("./settings/SettingsApp"));
  document.body.classList.add("settings-window");
  root.render(
    <StrictMode>
      <LiveAnnouncer />
      <WindowErrorBoundary windowLabel="settings" variant="standard">
        <Suspense fallback={null}>
          <Settings />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else if (label.startsWith("widget-") || label.startsWith("tile-")) {
  const WidgetWindow = lazy(() => import("./widgets/WidgetWindow"));
  document.body.classList.add("widget-window");
  root.render(
    <StrictMode>
      <WindowErrorBoundary windowLabel="widget" variant="compact">
        <Suspense fallback={null}>
          <WidgetWindow id={label.slice(label.indexOf("-") + 1)} />
        </Suspense>
      </WindowErrorBoundary>
    </StrictMode>,
  );
} else {
  document.body.classList.add("island-window");
  void Promise.all([
    import("./island/Island"),
    import("./store/system"),
    import("./store/agent"),
    import("./store/prefs"),
    import("./store/jobs"),
    import("./store/voice"),
    import("./store/files"),
    import("./store/reminders"),
    import("./store/stopwatch"),
    import("./store/emote"),
    import("./store/clips"),
    import("./store/mentor"),
    import("./store/agenda"),
    import("./store/mcpPrompt"),
    import("./store/area"),
    import("./store/shortcuts"),
    import("./store/widgets"),
  ]).then(
    async ([
      { Island },
      system,
      agent,
      prefs,
      jobs,
      voice,
      files,
      reminders,
      stopwatch,
      emotes,
      clips,
      mentor,
      agenda,
      mcpPrompt,
      area,
      shortcuts,
      widgets,
    ]) => {
      root.render(
        <StrictMode>
          <LiveAnnouncer />
          <WindowErrorBoundary windowLabel="island" variant="compact">
            <Island />
          </WindowErrorBoundary>
        </StrictMode>,
      );
      await Promise.allSettled([
        prefs.startPrefsFeed(),
        jobs.startJobsFeed(),
        voice.startVoiceFeed(),
        system.startSystemFeeds(),
        agent.startAgentFeed(),
        files.startFilesFeed(),
        reminders.startRemindersFeed(),
        stopwatch.startStopwatchFeed(),
        emotes.startEmoteFeed(),
        clips.startClipsFeed(),
        mentor.startMentorFeed(),
        agenda.startAgendaFeed(),
        mcpPrompt.startMcpPromptFeed(),
        area.startAreaFeed(),
        shortcuts.startShortcutsFeed(),
        widgets.startWidgetsFeed(),
      ]);
    },
  );
}
