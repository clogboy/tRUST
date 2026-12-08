# tRUST

Een browser op de [Servo](https://servo.org)-engine, met performance en privacy voorop.
Alles in Rust, alles GPU-gerenderd (WebRender), adblocking met uBlock Origin-lijsten.
Eén codebase voor Linux en Windows.

## Opzet in één plaatje

```
┌──────────────── tRUST-venster (winit) ───────────────┐
│ UI-webview   ui/index.html   HTML/CSS/JS             │ ← lokaal te bouwen, geen Rust nodig
├──────────────────────────────────────────────────────┤
│ Content-webview   de webpagina                       │
│   elke request → trust-privacy (uBO/EasyList) → ok / geblokkeerd
└──────────────────────────────────────────────────────┘
       beide webviews: Servo → WebRender → GPU
```

De UI is zelf een webpagina die **door Servo** wordt gerenderd. Daardoor:

- draait alles in één Rust-proces met GPU-rendering, zonder Electron of WebView2;
- werk je aan de UI met alleen een editor en een browser: open `ui/index.html` in Edge
  en een mock-engine speelt de Rust-kant na;
- is de koppeling UI ↔ Rust één klein JSON-protocol (`crates/trust-protocol`).

| Map | Wat | Waar je eraan werkt |
|---|---|---|
| `ui/` | Toolbar: HTML/CSS/JS, geen build-stap | Lokaal (deze PC) |
| `crates/trust-protocol` | Berichten tussen UI en engine | Beide; houd `ui/js/protocol.js` gelijk |
| `crates/trust-privacy` | Adblocking (uBO-syntax via `adblock`), URL-opschoning, adresbalk | Codespaces |
| `crates/trust-browser` | Servo inbedden, venster, input, IPC | Codespaces |
| `filters/lists.txt` | Welke filterlijsten (EasyList, EasyPrivacy, uBO) | Beide |
| `.devcontainer/` | Codespaces-omgeving met alle Servo-afhankelijkheden | — |
| `.github/workflows/build.yml` | Bouwt Linux- en Windows-versies | — |

## Werkwijze

**UI (lokaal, zonder Rust)**
1. Open `ui/index.html` in Edge of Chrome. Onder de toolbar zie je een testpagina en een
   log van alle berichten naar en van de (mock-)engine.
2. Wijzig HTML/CSS/JS, ververs de pagina. Gebruik alleen gangbare CSS (flexbox, variabelen):
   Servo rendert dit, niet Chromium.
3. Commit en push.

**Engine (Codespaces)**
1. Push deze repo naar GitHub en open een Codespace (Code → Codespaces → kies een machine
   met 8+ cores; 16 is veel sneller). De eerste keer worden pakketten en filterlijsten
   geïnstalleerd.
2. `cargo build -p trust-browser` — de eerste Servo-build duurt lang (30–60 min).
3. **Commit daarna `Cargo.lock`**: die legt vast welke Servo-versie iedereen gebruikt.
   De CI-build (`--locked`) faalt tot die er is.
4. Draaien met beeld: open de doorgestuurde poort 6080 (wachtwoord `vscode`), start in de
   terminal `DISPLAY=:1 cargo run -p trust-browser`. Codespaces heeft geen GPU; Mesa
   rendert dan in software, dus traag maar functioneel.

**Uitproberen op Windows (deze PC)**
Elke push naar `main` bouwt via GitHub Actions een Windows- en Linux-versie. Download
`trust-windows-x86_64` onder Actions → laatste run → Artifacts, pak uit en start
`trust.exe`. `ui/` en de filterlijsten zitten ernaast; die map kun je ook vervangen door
je lokale `ui/` om UI-wijzigingen direct in de echte browser te zien
(`trust.exe --ui C:\pad\naar\repo\ui`).

## Privacy nu

- Netwerkrequests van pagina's gaan langs de filterengine (EasyList, EasyPrivacy, uBO
  filters/privacy/badware/unbreak/quick-fixes, Peter Lowe). Per site uit te zetten met het schild.
- Tracking-parameters (`utm_*`, `fbclid`, `gclid`, …) worden verwijderd bij navigatie.
- Popups (`window.open`) worden geweigerd.
- Zoeken via DuckDuckGo (HTML-versie, zonder JavaScript); hostnamen worden HTTPS.
- Webpagina's kunnen het IPC-kanaal van de UI niet gebruiken.

## Roadmap

- Cosmetische filters (uBO `##`-regels) als CSS injecteren in de pagina.
- Strikte blokkade van hele sites (badware) met een waarschuwingspagina.
- Filterengine serialiseren voor snellere start, en lijsten automatisch bijwerken.
- Third-party cookies en referrers beperken, fingerprinting-oppervlak verkleinen via Servo-prefs.
- Tabbladen (meer content-webviews; protocol uitbreiden met `tab_id`).
- Cursor-vormen, IME, klembord, contextmenu.
