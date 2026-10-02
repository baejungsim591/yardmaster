import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Dashboard } from "./Dashboard";
import { DASHBOARD_LABEL, windowLabel } from "./lib/ipc";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");

// One bundle, two windows: the tray popover ("main") and the main window ("dashboard").
const isDashboard = windowLabel() === DASHBOARD_LABEL;

createRoot(root).render(<StrictMode>{isDashboard ? <Dashboard /> : <App />}</StrictMode>);
