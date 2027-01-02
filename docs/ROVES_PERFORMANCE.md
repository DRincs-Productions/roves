# Prestazioni e fluidità di Roves CEF

Il riferimento è la build Windows Release di CEF + SDL3 + wgpu, con Chrome
sullo stesso hardware e sugli stessi file. La priorità è la fluidità percepita.

## Lavoro aperto

1. **Primo accesso alle impostazioni.** Misurare dal clic al primo frame visibile,
   poi fino alla fine della transizione. Confrontare prima apertura e riaperture.
   Distinguere montaggio React, lettura dei salvataggi, layout e paint. Anticipare
   lavoro solo se il costo si ripete e il menu resta reattivo.
2. **Primo Start.** Misurare dal clic al primo frame della storia. Separare rete
   loopback, cache, moduli, decode, upload GPU e attese. Usare gli hint web
   standard se una risorsa critica è dichiarata. Valutare la preparazione della
   prima scena a cura del gioco se emerge un costo specifico. Misurare anche
   con una fixture JavaScript indipendente da Pixi. Evitare il precaricamento
   indiscriminato.
3. **CPU a riposo e durante il gioco.** Attribuire il carico all'host SDL3, al
   renderer CEF o al processo GPU. Contare risvegli, nuove texture e presentazioni
   nel menu fermo e durante la storia. Ridurre risvegli o presentazioni ridondanti
   se la traccia ne mostra il costo. Verificare input, timer, audio, resize e ripresa.
4. **Scatti intermittenti di presentazione.** Se ricompaiono, correlare gli stalli
   dell'host con acquisizione della superficie, submit, present e nuove texture
   CEF. Usare PresentMon e una traccia ETW per distinguere coda GPU, swap chain e
   DWM. Valutare le attese nel percorso wgpu-weld solo se risultano dominanti.
5. **Baseline pubblicabile.** Raccogliere risultati ripetibili sul gioco reale e
   riportarli nella wiki con commit, driver e condizioni di prova.

6. **Ritmo dei frame oltre 60 Hz e latenza.** Il ritmo unico (sotto) è provato solo a
   60 Hz: ripetere a 120/144 Hz e con cambio monitor. Misurare la latenza input-display
   con e senza `-roves-begin-frame-deadline=66` (trattino singolo: il player rifiuta gli
   switch `--roves-*` che non conosce).
7. **CPU del processo principale con il ritmo unico.** In media qualche punto in più del
   timer (sotto); attribuire il costo (attese GPU in welding, blit, begin frame).

## Ritmo unico pagina/schermo (24 dicembre 2026)

Commit `d3956de2103`, CEF `roves-package-chrome-windows-45`, GTX 1050, 60 Hz, finestra
1280x720. Tre giri alternati per scena, campioni dopo 22 s dall'avvio (dopo la scansione
di Defender). "Persi" sono i frame della pagina sostituiti prima di essere mostrati.

| Scena | Persi, `display` | Persi, `timer` | CPU processo principale, `display` / `timer` |
|---|---|---|---|
| Leggera | 1-3% | 3-14% | 53% / 47% di un core |
| GPU | 2% | 9-38% | 53% / 52% |
| CPU | 1-2% | 9-17% | 40% / 31% |

- Timestamp di `requestAnimationFrame`, 1°-99° percentile: 16,2-16,9 ms (`timer`
  16,6-16,8; CEF 154 senza la correzione 13,4-21,7).
- Compromesso: il momento in cui parte il callback è meno regolare (P99 19-23 ms contro
  18-19), ma il tempo passato alla pagina è regolare.
- `-roves-begin-frame-deadline=66` (Viz aspetta il frame nuovo) non cambia i frame persi:
  resta spento.
- Limiti: una sola GPU, una sola frequenza, contatori del player e non PresentMon.

## Finestra diretta: prototipo (26 dicembre 2026)

`cefsimple` (esempio ufficiale di CEF, finestra nativa, stile Alloy) sul nostro CEF
`roves-package-chrome-windows-45`, contro il player v0.10.2 e Chrome 159. GTX 1050, 60 Hz,
1280x720, tre giri alternati, campioni dopo 22 s. I frame sono letti dallo schermo (DXGI
Desktop Duplication di un numero disegnato dalla pagina), non dai contatori del player; il
ritardo va da `SendInput` al present che mostra il cambiamento. Valori: minimo-massimo.

| | Player v0.10.2 | Finestra diretta | Diretta + `--in-process-gpu --disable-direct-composition` | Chrome 159 |
|---|---|---|---|---|
| Ritardo tasto, mediana (tutte le scene) | 74-95 ms | 46-64 ms | 49-80 ms | 32-49 ms |
| CPU totale, scena leggera | 59-129% | 56-77% | 63-71% | 35-60% |
| CPU totale, scena GPU | 108-143% | 26-68% | 60-64% | 48-58% |
| Persi su ~600, leggera / GPU | 0-23 / 7-63 | 0-4 / 0-28 | 0-7 / 0-12 | 0-1 / 0-4 |

- I contatori del player sottostimano i frame persi: dallo schermo sono fino al 5% nella
  scena leggera e all'11% in quella GPU, contro l'1-3% dei contatori.
- `--roves-frame-latency=1` riduce il ritardo nella scena GPU (66-79 ms) ma non in quella
  leggera; `-roves-begin-frame-deadline=66` non aiuta. Nessuna delle due recupera il divario.
- Da verificare prima di adottarla: overlay di Steam, splash, cattura e input MCP, icone e
  finestre di dialogo. L'adozione è una decisione dell'utente.

## Finestra diretta: nel player (27 dicembre 2026)

`--roves-view=window` del player (build locale, stesso CEF `roves-package-chrome-windows-45`)
contro il player v0.10.2 e Chrome 159. Stesse condizioni e stessa lettura dallo schermo del
prototipo; due giri alternati, un valore per giro.

| | Player v0.10.2 | Player, finestra diretta | Chrome 159 |
|---|---|---|---|
| Ritardo tasto, mediana, leggera | 96 / 87 ms | 66 / 48 ms | 65 / 45 ms |
| Ritardo tasto, mediana, GPU | 82 / 92 ms | 63 / 50 ms | 26 / 45 ms |
| CPU totale, leggera | 104 / 135% | 65 / 69% | 54 / 57% |
| CPU totale, GPU | 58 / 121% | 48 / 46% | 39 / 44% |
| Persi su ~600, leggera | 15 / 25 | 3 / 0 | 0 / 0 |
| Persi su ~600, GPU | 4 / 27 | 0 / 15 | 4 / 0 |

- Totale dei frame persi nelle quattro prove: 71, 18 e 4.
- Con la finestra nascosta o mostrata di nuovo la pagina riceve `visibilitychange` in
  37-140 ms, come nel percorso attuale (29-83 ms).
- Limiti: due giri, una sola GPU, 60 Hz. Con Steam attivo il player aggiunge `--in-process-gpu`
  (serve all'overlay): misurato solo sul prototipo, nella tabella sopra.

## CEF con PGO (29 dicembre 2026)

Player pubblicato v0.10.4 (vista diretta), cambiando solo i file del CEF:
`roves-package-chrome-windows-45` contro `roves-package-pgo-windows-48` (profili PGO di Chrome,
`chrome_pgo_phase=2`, senza ThinLTO). GTX 1050, 60 Hz, 1280x720, cache già calda, giri alternati,
campioni dopo 22 s. Il pacchetto PGO contiene anche le modifiche Chromium roves.18-20, estranee a
queste scene.

Scena a lavoro fisso (mediana di 15 ripetizioni per giro, ms, più basso è meglio; minimo-massimo
dei giri 2-4):

| Fase | Senza PGO | Con PGO |
|---|---|---|
| Creazione e layout di elementi della pagina | 89,6-93,4 | 70,9-73,7 |
| JSON | 19,9-20,7 | 16,8-17,6 |
| Testo ed espressioni regolari | 29,0-29,5 | 25,4-26,6 |
| Map, ordinamento, stringhe | 146,8-147,8 | 139,5-141,8 |
| Oggetti e garbage collector | 35,0-37,6 | 33,1-36,1 |
| Calcolo numerico | 21,5-22,7 | 21,4-21,5 |
| 60.000 chiamate WebGL | 20,2-20,7 | 21,6-21,8 |
| Media geometrica | 38,1-39,3 | 35,5-36,0 |

Il primo giro senza PGO è escluso: tutte le fasi erano più lente, anche il calcolo numerico
(media 47,4; il primo con PGO 36,1).

| Scena WebGL leggera, tre giri | Senza PGO | Con PGO |
|---|---|---|
| Intervalli `requestAnimationFrame`, P95 / P99 | 17,1 / 17,2-17,4 ms | 17,1 / 17,3 ms |
| Intervalli oltre 25 ms | 0 | 0 |
| CPU totale (di un core) | 39-54% | 40-50% |
| RAM privata, tutti i processi | 202-207 MB | 200-205 MB |

- `libcef.dll`: da 321,5 a 300,6 MB.
- Guadagno nel codice C++ di Chromium: pagina circa -20%, JSON -14%, testo -10%. Il JavaScript
  compilato dal JIT non cambia. Le chiamate WebGL costano circa il 6% in più (1 ms ogni 60.000).
- A gioco leggero non cambia nulla di misurabile: CPU, RAM e fluidità restano nella variabilità.
- Adottato nella CI del player Windows (`ROVES_CEF_PACKAGE_TAG`). macOS e Linux restano senza PGO.
- Limiti: un solo PC, intervalli letti dalla pagina e non da PresentMon, avvio non misurato.

## CEF senza Chrome: primo pacchetto (30 dicembre 2026)

`roves-package-content-windows-50` (ramo CEF `roves/content-bootstrap`: libcef parte dal solo
livello `//content` di Chromium, niente `//chrome/browser`; senza PGO) contro
`roves-package-pgo-windows-48`, stesso player v0.10.4 e stesse condizioni della sezione precedente.
Tre giri alternati per riga, minimo-massimo. Il gioco è visual-novel-template.

| | CEF con PGO | Senza Chrome |
|---|---|---|
| `libcef.dll` / cartella del player | 300,6 / 419 MB | 226,7 / 301 MB |
| Processi, menu del gioco | 6 | 5 |
| RAM privata, menu / inizio della storia | 285-293 / 431-439 MB | 255-256 / 397-399 MB |
| RAM privata, scena leggera | 200-202 MB | 168 MB |
| Inizializzazione di CEF, a caldo | 178-306 ms | 94-108 ms |
| Gioco visibile dall'avvio, a caldo | 1336-1449 ms | 1131-1314 ms |
| CPU totale, scena leggera (di un core) | 48-51% | 44-56% |
| P95 / P99, scena leggera | 17,1-17,2 / 17,2-17,3 ms | 17,1 / 17,2-17,3 ms |
| Elementi della pagina e layout, lavoro fisso | 72,9-77,4 ms | 86,1-90,2 ms |
| Media geometrica, lavoro fisso | 35,4-37,0 ms | 38,4-38,9 ms |

- Il lavoro fisso è più lento perché questo pacchetto non ha il PGO: i valori sono quelli di
  `roves-package-chrome-windows-45`. La variante da valutare è senza Chrome *con* PGO.
- Un solo intervallo oltre 25 ms (50 ms) in un giro senza Chrome; nessuno con il PGO.
- La stessa pagina di prova delle API web (salvataggi, WebGL2, WebGPU, audio, video, worker, font,
  permessi) dà gli stessi esiti nei due CEF, tranne tema scuro, ClearType, elenco delle lingue e
  permessi di blocco di puntatore e tastiera, corretti nel commit CEF `5aff0e3a7`. Nel pacchetto
  `roves-package-content-windows-51` lingue e blocchi coincidono. Guardato sullo schermo, nella vista
  diretta e in quella fuori schermo: tema scuro, controlli, colori di sistema, emoji e scritture non
  latine sono a posto, e il testo `system-ui` e `serif` è identico al pixel a quello del CEF con PGO.
- Font predefiniti: `monospace` era Courier New invece di Consolas, `cursive` Script invece di Comic
  Sans MS, e mancavano le scelte per scrittura (giapponese, coreano, cinese, arabo, devanagari).
  Corretto con i valori di Chrome (`chrome/browser/ui/prefs/prefs_tab_helper.cc`,
  `chrome/app/resources/locale_settings_win.grd`) nel commit CEF `0c6765082`; verificato sul pacchetto 53 (sezione seguente).
- Con lo schermo spento o la sessione bloccata Chromium considera nascosta la pagina: il gioco resta
  sulla schermata iniziale e prosegue appena lo schermo si riaccende, con ogni CEF. Una finestra a
  tutto schermo davanti al player non ha questo effetto. Le misure valgono solo a schermo acceso.
- Steam con il client reale (pacchetto Steam v0.10.4 con i file di CEF 51): l'overlay si apre sopra
  il gioco e si chiude nella vista diretta e in quella fuori schermo, uscita 0.
- Non ancora provati: macOS e Linux.

## CEF senza Chrome con PGO (30 dicembre 2026)

`roves-package-content-pgo-windows-53` (senza `//chrome/browser`, profili PGO di Chrome, font
predefiniti di Chrome) contro `roves-package-pgo-windows-48`, stesso player v0.10.4, stesso PC
(GTX 1050, 12 GB di RAM), schermo acceso. Tre giri alternati, minimo-massimo; le righe con un solo
valore per CEF sono un giro solo.

| | CEF con PGO | Senza Chrome, con PGO |
|---|---|---|
| `libcef.dll` / cartella del player | 300,6 / 419 MB | 213,4 / 289 MB |
| RAM privata, scena leggera | 200-208 MB | 166-168 MB |
| CPU totale, scena leggera (di un core) | 31-52% | 39-47% |
| P95 / P99, scena leggera | 16,9-17,1 / 17,1-17,2 ms | 17,0-17,1 / 17,2 ms |
| Elementi della pagina e layout, lavoro fisso | 71,6-73,5 ms | 69,3-71,2 ms |
| Media geometrica, lavoro fisso | 35,5-36,5 ms | 35,9-36,3 ms |
| Processi, gioco vero | 6 | 5 |
| RAM privata, menu / inizio della storia | 287 / 424 MB | 255 / 399 MB |
| Gioco visibile dall'avvio, a caldo | 1401 ms | 1236 ms |
| Vista fuori schermo: CPU / P99 / RAM | 105% / 23,1 ms / 215 MB | 100% / 22,5 ms / 176 MB |

- Il lavoro fisso è alla pari: il PGO recupera il ritardo del primo pacchetto senza Chrome. CPU e
  fluidità sono alla pari entro la variazione tra i giri.
- La pagina con tema scuro, controlli, `monospace`, `cursive`, emoji e scritture non latine è
  identica a quella del CEF con PGO (nessun pixel con differenza oltre 8 su 255).
- API web: 42 esiti raccolti con entrambi. Differenze: il salvataggio persistente e il MIDI sono
  concessi senza chiedere invece di restare in attesa, e c'è un nome globale in meno.
- A freddo, con la RAM del PC quasi esaurita, entrambi i CEF hanno impiegato 20-59 s a caricare la
  pagina. Il player perdeva la host API, o il gioco, dopo 10 s: corretto nel commit `2f55c98c4ee`.
- **Adottato nel player Windows** con `roves-package-content-pgo-windows-54` (lo stesso, più
  `CefTaskManager` riscritto su `//content` per `get_processes` di MCP). CI completa verde (run
  52819203782) e pacchetto della CI provato sul PC: gioco dal menu alla storia, schermo intero e
  memoria della finestra in quattro avvii, elenco dei processi con la stessa memoria privata
  indicata da Windows.
- Dal 2026-12-31 il pacchetto è `roves-package-content-pgo-windows-62`: uguale al 54, ma senza il
  file `debug.log` che il 54 scriveva accanto a `play.exe` (fork CEF `46a8308b7`). Le misure sopra
  sono del 53 e non sono state ripetute.
- **Adottato nel player Linux** (2026-12-31) con `roves-package-content-pgo-linux-63`: gate completo
  verde (run 52988159738: grafica via software, Steam emulato, MCP, audio, sandbox). Velocità e memoria
  su Linux non sono state misurate.
- **Adottato nel player macOS** (2027-01-01) con `roves-package-content-pgo-macos-70`: gate completo
  verde (run 53126828297: Metal, sandbox, salvataggi, pacchetto Steam senza client, MCP). Archivio del
  CEF 111 MB contro 174 (`roves-package-chrome-macos-41`). Velocità e memoria su macOS non sono state
  misurate, e nessuna prova su un Mac reale.
- Testi del browser tolti da `locales/` (2027-01-01, fork CEF `49dfe2744`, `roves-package-content-pgo-windows-71`):
  da 4.145 a circa 680 testi per lingua, cartella da 16,7 a 1,7 MB. I testi rimasti sono uguali in
  tutte le 220 lingue e varianti; pagina con moduli, date, file, video e audio in italiano identica
  al pixel (GTX 1050, vista fuori schermo).

### Cosa resta da togliere in fase di build (2027-01-01)

Grafo `out/roves_content` (`ninja -t inputs libcef`) e testi dentro `libcef.dll` della v0.10.5:

- Il grafo compila circa 34.400 sorgenti. Sincronizzazione, criteri aziendali, accesso con account
  Google, aggiornamenti, compilazione moduli, `zucchini`, `private_ai` e codice di prova sono meno di
  1.000, circa il 3%.
- Nella DLL pubblicata quasi tutti non lasciano tracce: il link scarta già il codice non usato
  (`/OPT:REF`, `/OPT:ICF`). Toglierli accorcia la compilazione, non il pacchetto né la memoria.
- Restano residui piccoli: `optimization_guide`, parti di `openscreen` e di Headless.
- Il resto (WebRTC, WebNN con TFLite e XNNPACK, WebAuthn, Bluetooth, audio IAMF) serve alle API web,
  che il player conserva tutte.
- Esito: nessuna build del motore solo per questi tagli. Includerli nella prossima build necessaria
  per altri motivi (aggiornamento di CEF, ThinLTO, codec). Limite della prova: la ricerca dei testi
  indica la presenza di un'area, non i suoi byte; per quelli serve il file map del link.

## CEF con ThinLTO (2 gennaio 2027)

`roves-package-content-pgo-lto-windows-74` contro `roves-package-content-pgo-windows-71`: stesso
codice, più ThinLTO (`use_thin_lto`, `thin_lto_enable_optimizations`, `thinlto_optimize_max` per
`libcef`, come `chrome.dll`). Stesso player v0.10.7, stesso PC (GTX 1050, 60 Hz), vista diretta,
giri alternati. Mediana (minimo-massimo).

| | PGO | PGO e ThinLTO |
|---|---|---|
| Elementi della pagina e layout, lavoro fisso, 5 giri | 71,4 (70,7-71,7) ms | 52,5 (51,7-53,6) ms |
| JSON | 17,4 (16,9-17,7) ms | 16,3 (16,1-16,6) ms |
| 60.000 chiamate WebGL | 20,0 (19,8-20,7) ms | 20,2 (20,0-20,6) ms |
| Media geometrica di tutte le fasi | 35,6 (35,1-36,4) ms | 33,5 (33,0-34,2) ms |
| Gioco vero: CPU nei primi 14 s, 5 giri | 11,8 (11,3-12,5) s | 11,1 (10,8-11,8) s |
| Gioco vero: visibile dall'avvio | 1229 (1032-1317) ms | 1136 (1103-1345) ms |
| Gioco vero: RAM privata | 258 (254-258) MB | 258 (258-260) MB |
| Scena leggera: CPU di un core, 4 giri | 46% (46-48) | 47% (42-49) |
| Scena leggera: P95 / P99 | 17,1 / 17,2 ms | 17,1 / 17,2 ms |
| `libcef.dll` / zip del CEF | 213,4 / 116 MB | 231,5 / 127 MB |

- Il guadagno è nel codice C++ di Chromium: pagina circa -26%, CPU del gioco vero circa -6%
  all'avvio e nel menu (in tutte le cinque coppie). JavaScript del JIT e WebGL non cambiano.
- Nelle scene solo WebGL non cambia nulla: CPU, P95/P99 e RAM restano nella variabilità (la scena
  `cpu` ha avuto un disturbo esterno negli ultimi giri di entrambi e non serve al confronto).
- Costo: circa 11 MB in più da scaricare. La build sta nei runner gratuiti: link di 78 minuti
  invece di circa 46, 5 GB di file di paging, cache ThinLTO di 1,7 GB.
- Adottato nella CI del player Windows, secondo la condizione dell'utente (almeno 3% di CPU in
  meno, ripetibile, RAM e avvio non peggiori). macOS e Linux restano senza ThinLTO.
- Limiti: un solo PC; `requestAnimationFrame` e non PresentMon; gioco fermo al menu.

## Durante la storia (2 gennaio 2027)

Gioco completo (modello di visual novel), pilota automatico che avanza ogni 1,5 s, 1280x720, GTX 1050,
60 Hz, giri alternati. Intervalli di `requestAnimationFrame`, non PresentMon.

**Player v0.10.9 e Chrome, 3 giri da 45 s.** P95 17 ms e P99 17,1-17,2 ms in entrambi, CPU pari
(67-70% e 66-68% di un core). RAM 398-530 MB contro 310-337 MB, causa non ancora cercata. Il player
ha 7-13 frame oltre 25 ms (massimo 83-117 ms) quando si apre e si chiude la finestra sfocata del
nome; Chrome con le cache piene 5-6 (massimo 50 ms).

**Causa trovata, parziale.** Senza il livello Chrome il motore non aveva cartelle per le cache degli
shader né cache del codice V8. Ora le ha (`roves_content_browser_client.cc`), e i file
impacchettati hanno un ETag stabile tra gli avvii. Gioco impacchettato, avvii 4-7 (mediana):

| | v0.10.9 | Cache su disco |
|---|---|---|
| Tempo oltre 16,7 ms nei frame lunghi, primi 12 s | 241 ms | 142 ms |
| Frame oltre 25 ms | 5,5 | 4 |
| Frame più lungo alla chiusura della finestra | 83-133 ms | fino a 50 ms |
| Frame più lungo all'apertura | 83-133 ms | 100-117 ms (33 in un giro) |
| CPU di un core / RAM privata | 67% / 515 MB | 67% / 513 MB |

- La prova separata del solo motore (7 avvii a caldo per parte) dà circa 250 e 166 ms: stesso verso,
  ma i singoli giri si sovrappongono. Nessun guadagno dimostrato sul tempo di avvio.
- **Resta aperto** lo scatto di circa 100 ms all'apertura della finestra.
- Nel gioco, non nel motore: un `setTimeout` di circa 45 ms di `narration-hooks` (macchina da
  scrivere) causa frame da 33-50 ms anche in Chrome.

**Video.** VP9 1080p a 30 fps caricato in WebGL con una riga di testo che cambia, 15 s: 450-451
fotogrammi mostrati, nessuno perso, P99 17,1 ms, massimo 17,5 ms; CPU 79-82% di un core contro
67-81% di Chrome (due giri validi di Chrome, il terzo scartato perché la finestra era nascosta).

## Protocollo

- Tre coppie alternate di prove Roves e Chrome. Stesso dist, viewport, DPR,
  refresh e risoluzione del canvas. Registrare profilo nuovo e riaperture a caldo
  separatamente, tenendo una sola finestra sotto misura.
- Misurare avvio, menu fermo, impostazioni, Start e scrittura di una battuta.
  Raccogliere P95/P99 dei frame mostrati, sequenze di frame mancati, latenza
  input-display e CPU/GPU per processo. A 60 Hz il riferimento è 16,67 ms.
- I timestamp di present del player misurano il lavoro dell'host. Per i frame
  mostrati usare PresentMon. Annotare eventuali limiti ETW e della traccia.
- Consultare il riferimento Chromium fissato prima di ogni intervento. Cambiare
  una variabile alla volta e ripetere la prova a parità di condizioni.
  Accettare miglioramenti ripetibili che preservino input, audio, resa e salvataggi.

Le istruzioni per avviare la build CEF e raccogliere le misure sono nel
[README del player](../support/cef-windows-player/README.md#presentmon-comparison-with-chrome).

## Vista diretta: default su Windows (28 dicembre 2026)

Dal 28 dicembre 2026 i pacchetti Windows normale e MCP usano la vista diretta; Steam, macOS e
Linux restano fuori schermo (README del player, "Windowed view"). Riferimento Chromium
(CEF 154): `ui/views/win/hwnd_message_handler.cc`, `SizeConstraintsChanged` mette
`WS_THICKFRAME` anche alla finestra figlia e `OnGetMinMaxInfo` lascia il massimo di Windows, cioè
la dimensione del desktop; welding toglie lo stile, così la pagina copre anche una finestra più grande.

### Released v0.10.3 packages on a GTX 1050 (2026-12-28)

The published Windows zips, 1280x720 at 60 Hz, light WebGL scene, 44 s sample, one run each, page
`requestAnimationFrame` intervals: direct view P95 17.2 / P99 17.5 ms, 2 intervals over 25 ms;
`--roves-view=offscreen` P95 19.6 / P99 22.1 ms, 5 over 25 ms. The MCP fixture smoke passes there.

Other runs of the same freshly extracted packages showed single gaps of 0.25-1.8 s early in the
sample. Microsoft Defender was using nearly the whole CPU for about 10 s after launch, in both
views, and a control process unrelated to the player stalled for up to 1.5 s in the same seconds.
Before blaming the player for a long gap near startup, run such a control process beside it.
