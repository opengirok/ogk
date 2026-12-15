import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";

const api =
  import.meta.env.MODE === "desktop"
    ? (await import("./api/desktop")).desktop
    : (await import("./api/fixture")).makeFixture();

createRoot(document.getElementById("root")!).render(<App api={api} />);
