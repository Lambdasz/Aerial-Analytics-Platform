import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "@blueprintjs/core/lib/css/blueprint.css";
import "@blueprintjs/icons/lib/css/blueprint-icons.css";
import "leaflet/dist/leaflet.css";
import "./styles/tokens.css";
import "./styles/vendor-theme.css";
import "./App.css";
import "./lib/theme";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
