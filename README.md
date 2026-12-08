# tRUST

Een browser op de [Servo](https://servo.org)-engine met een [Slint](https://slint.dev)-UI,
met performance en privacy voorop: multicore, GPU-rendering, geen CPU-kopieën tussen
lagen, adblocking met uBlock Origin-lijsten. Eén codebase voor Linux en Windows.

## Opzet

```
┌──────────── Slint-venster (ui/browser.slint) ────────────┐
│  ← → ↻  [ adresbalk ...................... ]  🛡 12       │  Slint-componenten
├───────────────────────────────────────────────────────────┤
│                                                           │
│  Webview { }   ← GPU-texture van Servo, geen CPU-kopie     │  ui/webview.slint
│  muis / toetsen / scroll  → Servo                         │
│                                                           │
└───────────────────────────────────────────────────────────┘
   elke request van de pagina → trust-privacy (uBO/EasyList) → ok / geblokkeerd
```

Slint is eigenaar van het venster. Servo rendert in een GPU-texture die Slint direct
toont (zie Rendering). UI en Rust praten direct met elkaar: de `.slint`-files declareren
properties (`loading`, `blocked`, …) en callbacks, en Rust vult en implementeert die. Er
is geen IPC-laag tussen UI en engine, en een webpagina kan de UI dus ook niet aanspreken.

De koppeling Servo ↔ Slint (`crates/trust-browser/src/webview/` en `ui/webview.slint`)
komt uit Slint's [Servo-voorbeeld](https://github.com/slint-ui/slint/tree/master/examples/servo)
(MIT). Bestanden die we aanpasten beginnen met "tRUST: modified". Servo zelf komt van
crates.io (`servo` 0.7); Slint is vastgepind op dezelfde commit als dat voorbeeld, omdat
de nieuwste Slint en Servo nu niet samen te bouwen zijn (servo/mozjs#831).

| Map | Wat | Waar je eraan werkt |
|---|---|---|
| `ui/browser.slint` | Het venster: toolbar, adresbalk, schild | Lokaal (deze PC) |
| `ui/webview.slint` | Het pagina-vlak (uit Slint's voorbeeld, + sneltoets-hook) | Lokaal |
| `crates/trust-browser` | Opstarten, privacy-koppeling; `src/webview/`: Servo in Slint, zero-copy per platform | Codespaces |
| `crates/trust-privacy` | Adblocking (uBO-syntax via `adblock`), URL-opschoning, adresbalk-logica | Codespaces |
| `filters/lists.txt` | Welke filterlijsten (EasyList, EasyPrivacy, uBO) | Beide |
| `tools/ui-check` | Compileert de `.slint`-files met de echte Slint-compiler via Node | Beide, en CI |
| `.devcontainer/` | Codespaces-omgeving met alle Servo-afhankelijkheden | — |
| `.github/workflows/build.yml` | Bouwt Linux- en Windows-versies | — |

## Architectuurprincipes

**Servo als basis, en de rest eromheen.** Servo bestaat zelf uit open-source componenten
die multicore en GPU al regelen:

| Laag | Component | Multicore / GPU |
|---|---|---|
| HTML-parser | html5ever | — |
| CSS-styling | Stylo (ook in Firefox) | Parallel over alle cores |
| Layout | Servo layout | Deels parallel |
| Rendering | WebRender | GPU; scènes in aparte threads |
| Netwerk/TLS | hyper, rustls | Async, geen OpenSSL |
| JavaScript | SpiderMonkey (via mozjs) | Eigen JIT- en GC-threads |
| Procesmodel | Constellation, een script-thread per site | Sites draaien parallel |

Wij voegen toe: de Slint-schil, de privacylaag (adblock-rust van Brave) en later opslag.
Servo embedden we als geheel via de embedding-API; onderdelen ván Servo vervangen
(een andere JS- of layout-engine) is niet realistisch.

**Drie vaste regels:**

1. **De UI-thread doet alleen UI.** Geen werk per netwerkverzoek, geen zware taken bij
   het opstarten. Wat op de UI-thread terechtkomt, remt zowel de UI als het laden van
   pagina's.
2. **Blokkeren gebeurt in Servo's netwerklaag, op de netwerk-threads.** Doel: een
   thread-safe filter dat Servo direct aanroept, met één gedeelde filterengine. De huidige
   aanpak (via de webview-delegate, dus via de UI-thread) is tijdelijk. Servo heeft voor
   zover bekend nog geen publieke hook hiervoor: dat wordt een kleine bijdrage aan Servo
   zelf, of tijdelijk een eigen patch. **Dit is het eerste onderzoekspunt** zodra de basis bouwt.
3. **Geen CPU-kopieën tussen lagen.** Data die op de GPU staat blijft op de GPU (zie
   Rendering). Eén goedkope kopie óp de GPU is toegestaan; via het RAM nooit, behalve in
   het vangnet voor machines zonder GPU.

**Opstarten:** de filterengine wordt niet bij elke start uit de tekstlijsten opgebouwd
(honderden ms), maar geserialiseerd op schijf bewaard en in een achtergrondthread
geladen, parallel aan het starten van Servo. Verzoeken gaan nooit ongefilterd door: is de
engine nog niet klaar, dan wacht het verzoek kort.

## Werkwijze

**UI (lokaal, zonder Rust)**
1. Installeer in VS Code de extensie **Slint** (staat in de aanbevolen extensies). Die
   geeft foutmeldingen, autocompletion en een live preview van `ui/browser.slint`.
   Het pagina-vlak toont in de preview een placeholder, omdat daar geen Servo meedraait.
2. Controle zoals CI die doet: `cd tools/ui-check`, `npm install`, `npm run check`.
3. Commit en push.

**Engine (Codespaces)**
1. Open een Codespace (Code → Codespaces) op de machine met 4 cores: de grootste die
   dit account zonder Codespaces-betaling krijgt. Met betaling ingesteld zijn 8 of 16
   cores beschikbaar en veel sneller.
2. `cargo build -p trust-browser`. De eerste Servo-build duurt op 4 cores lang
   (schatting 1,5–2,5 uur); daarna gaan builds incrementeel. De schijf (32 GB) is krap.
3. **Commit daarna `Cargo.lock`**: die legt vast welke Servo-versie iedereen gebruikt.
   De CI-build (`--locked`) faalt tot dat bestand er is.
4. Draaien met beeld: open poort 6080 (wachtwoord `vscode`) en start
   `DISPLAY=:1 cargo run -p trust-browser`. Codespaces heeft geen GPU, dus het rendert
   in software: traag, maar je kunt het testen.

**Uitproberen op Windows (deze PC)**
Elke push naar `master` bouwt via GitHub Actions een Windows- en Linux-versie. Download
`trust-windows-x86_64` onder Actions → laatste run → Artifacts, pak uit en start
`trust.exe`. De UI zit in de exe gecompileerd. Een UI-wijziging zie je in de echte
browser dus pas na een nieuwe build; voor snel itereren is de live preview er.

## Rendering: geen CPU-kopie tussen Servo en Slint

Besluit: frames gaan van Servo naar Slint **zonder via het RAM te gaan**. Servo's
GL-texture wordt gedeeld met Slint's wgpu-renderer, op de GPU. Omdat Servo OpenGL
gebruikt en Slint Vulkan/D3D12, blijft er één kopie óp de GPU over (een blit die ook het
beeld spiegelt); die kost vrijwel niets. Helemaal nul kopieën kan pas als beide dezelfde
GPU-API gebruiken; dat is iets voor de lange termijn.

| Platform | Pad (zoals in Slint's [Servo-voorbeeld](https://github.com/slint-ui/slint/tree/master/examples/servo)) |
|---|---|
| Linux | Vulkan-image met `VK_KHR_external_memory_fd`, in GL geïmporteerd via `GL_EXT_memory_object_fd` |
| Windows | Gedeelde D3D11-texture (ANGLE/Surfman), geopend in D3D12 |

Uitleg: [Servo with Slint update](https://slint.dev/blog/servo-with-slint-update).

- **In de code:** het zero-copy-pad uit Slint's voorbeeld
  (`src/webview/rendering_context/`: `vulkan.rs`, `directx.rs`).
- **Vangnet:** lukt het GPU-pad niet (geen bruikbare GPU, zoals in Codespaces), dan valt
  de webview vanzelf terug op teruglezen via de CPU en meldt dat in de log
  (`[GPU] ... falling back to software`). Afdwingen voor testen: `SLINT_SERVO_FORCE_SOFTWARE=1`.
- **Hardware/software-schakelaar:** de knop rechts in de werkbalk toont wat er écht draait:
  **GPU** groen (hardware-GPU, zero-copy), **GPU** oranje (GPU, maar frames via de CPU
  teruggelezen) of **CPU** (software-adapter: WARP op Windows, lavapipe op Linux). Klik
  erop voor details en om te wisselen; de browser slaat de keuze op en herstart op
  dezelfde pagina. Eenmalig via de opdrachtregel: `trust --render software` (of
  `hardware`). Instellingen staan in `%APPDATA%\tRUST\settings.txt` (Linux:
  `~/.config/tRUST/settings.txt`).
- **Testen:** Codespaces heeft geen GPU; het zero-copy-pad test je met de Windows-build
  uit CI op een echte machine.

## Privacy nu

- Netwerkrequests van pagina's gaan langs de filterengine (EasyList, EasyPrivacy, uBO
  filters/privacy/badware/unbreak/quick-fixes, Peter Lowe). Per site uit te zetten met het
  schild. Dit loopt nu nog via de UI-thread; zie regel 2 hierboven.
- Tracking-parameters (`utm_*`, `fbclid`, `gclid`, …) worden verwijderd bij navigatie.
- Popups (`window.open`) worden geweigerd.
- Zoeken via DuckDuckGo (HTML-versie); hostnamen worden HTTPS.

## Grenzen en risico's

- **Niet alles is Rust.** SpiderMonkey is C++, media loopt via GStreamer (C), WebGL op
  Windows via ANGLE (C++). Het kritieke pad (styling, layout, rendering) is wel Rust.
- **Webcompatibiliteit.** Servo is nog experimenteel: veel sites werken, niet alle. Dat
  bepaalt in de praktijk meer dan de architectuur.
- **Een zeldzame engine is zelf herkenbaar.** Een "Servo"-fingerprint valt op tussen
  Chrome en Firefox. Blokkeren en URL-opschoning helpen echt, maar maken je niet onzichtbaar.
- **Beveiliging.** Servo heeft een multiprocess-modus met sandbox, maar die is minder
  volwassen dan in Chromium of Firefox, zeker op Windows. Aandachtspunt vóór dagelijks gebruik.

## Licenties

Servo: MPL-2.0. De webview-module uit Slint's voorbeeld: MIT (licentietekst in
`crates/trust-browser/src/webview/LICENSE-MIT`). Slint zelf: kies GPLv3, de royalty-free licentie (gratis voor desktop-apps,
met naamsvermelding, bijvoorbeeld een "Made with Slint"-vermelding in een Over-venster)
of een commerciële licentie. Leg die keuze vast voordat je builds verspreidt.

## Roadmap

In volgorde:

1. Basis werkend krijgen in Codespaces (`cargo build`, `Cargo.lock` committen).
2. Zero-copy-pad controleren op een echte Windows-machine (CI-build).
3. Onderzoek: filter-hook in Servo's netwerklaag (regel 2); daarna blokkeren daarheen
   verplaatsen.
4. **uBO-niveau blokkeren** (zie hieronder): cosmetische filters, scriptlets, redirects.
5. Filterengine geserialiseerd en in de achtergrond laden; lijsten automatisch bijwerken.
6. Terug naar een Slint-release zodra servo/mozjs#831 is opgelost.

### uBO-niveau blokkeren

De extensie uBlock Origin zelf kan niet in Servo draaien (Servo ondersteunt geen
WebExtensions). We gebruiken wel uBO's filterlijsten en een engine die uBO's syntax leest
(`adblock-rust`, zoals Brave). Netwerkfilters werken al; dit ontbreekt nog:

| Functie | Wat de engine levert | Wat wij moeten bouwen |
|---|---|---|
| Cosmetische filters (`##`, ook procedurele als `:has()`) | CSS-selectors per pagina | CSS in de pagina injecteren via Servo |
| Scriptlets (`##+js(...)`, o.a. tegen anti-adblock) | Het script per pagina | uBO's scriptlet-bestand laden; script vóór paginascripts injecteren via Servo |
| Redirects (`$redirect=`) | Welke neutrale vervanger | Die vervanger als antwoord leveren (kan via `load_web_resource`) |

Eerst uitzoeken: biedt Servo 0.7 een manier om per pagina CSS en scripts te injecteren
(user stylesheets/scripts)? Zo niet, dan is dat net als de netwerk-hook een bijdrage aan
Servo zelf.

**Licentie:** uBO's scriptlets en lijsten (uAssets) zijn GPLv3. Lijsten bij het starten
downloaden is geen probleem; uBO's scriptlet-code ín de browser meeleveren heeft gevolgen
voor de licentie van tRUST. Die keuze maken vóórdat we scriptlets bundelen.

Daarna:

- Strikte blokkade van hele sites (badware) met een waarschuwingspagina.
- Third-party cookies en referrers beperken, fingerprinting verkleinen via Servo-prefs.
- Tabbladen (meerdere webviews, Slint-tabbalk), cursor-vormen, IME, klembord, contextmenu.
