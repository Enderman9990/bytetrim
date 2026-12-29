import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "@fontsource-variable/space-grotesk";
import "./styles.css";
import App from "./App";
import Quick from "./Quick";
import { restoreSettings } from "./storage";

restoreSettings().then(() => ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {location.hash === "#quick" ? <Quick /> : <App />}
  </React.StrictMode>,
));
