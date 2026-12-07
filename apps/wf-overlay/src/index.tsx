import { render } from "solid-js/web";
import { App } from "./App";
import { EspCanvas } from "./components/EspCanvas";
import "./index.css";

const root = document.getElementById("root");
if (root) {
  const view = new URLSearchParams(window.location.search).get("view");
  render(() => (view === "esp" ? <EspCanvas /> : <App />), root);
}
