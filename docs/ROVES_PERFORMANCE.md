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
