import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "@fontsource-variable/space-grotesk";
import "./styles.css";
import App from "./App";
import Mobile from "./Mobile";
import Quick from "./Quick";
import { ErrorBoundary } from "./ErrorBoundary";
import { restoreSettings } from "./storage";

restoreSettings().then(() => ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>{/Android/.test(navigator.userAgent) ? <Mobile /> : location.hash === "#quick" ? <Quick /> : <App />}</ErrorBoundary>
  </React.StrictMode>,
));
