// Menyalakan jendela Tilik di halaman ini. Gambarnya dikerjakan nsh.js, isinya tilik.wasm.
import { createPlayer } from "./nsh.js";

const player = await createPlayer(document.getElementById("app"), { wasm: "tilik.wasm", dialogs: "viewport", idiom: "desktop" });
player.wasm.tilik_port(Number(location.port));
player.runRust();
