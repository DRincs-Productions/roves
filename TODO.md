# TODO — cose da fare su Roves

Backlog di lavoro noto ma non ancora fatto: player CEF desktop (`support/cef-*`) e, per
Android/iOS, il motore Servo al tag `v0.7.15`. Le modifiche già fatte sono nella cronologia
git (il vecchio changelog, fermo al 28 novembre 2026, è a [roves 791eff000a6](https://github.com/DRincs-Productions/roves/blob/791eff000a6/CUSTOMIZATIONS.md)) e
[`AGENTS.md`](./AGENTS.md) descrive il protocollo da seguire quando si chiude uno di questi
punti.

Questo file contiene solo lavoro **non ancora fatto**. Una volta completata una voce, va
rimossa da qui (il dettaglio resta nel messaggio di commit e nel README del componente).

## Mod e DLC — rilasciati (player v0.9.2, roves-api 0.11, roves-cli 0.6), resto da fare

Fatto il 27-28 novembre 2026: scoperta, compatibilità, DLC ufficiali tramite registro
(`roves-dlc.json` -> `game/roves-game.json`), versione più recente vince, stato, route e modulo
`mods` nei tre player (`support/cef-windows-player/src/mods.rs`), roves-api (`mods`,
`process.relaunch`), roves-cli (`roves mod create/init/dev/check/pack`, `bundle --dlc/--no-mods`,
librerie condivise da entry chunk con il nome del pacchetto), roves-action (`mods`, `dlc`,
`project-dir`) e Packmaster (schermata "Mods & DLC"). Pin del player a intervallo `v0.9.x`. Da fare:

- [ ] **Mod kit:** `roves bundle` scrive per i modder i tipi dell'API passata a `loadAll`, le librerie condivise, nome e versione del gioco; `roves mod init --kit`. (Il resto di roves-cli è fatto: `mod init/dev/check/pack`, registro `roves-dlc.json`, `bundle --dlc/--no-mods/--project-dir`.)
- [ ] **`roves mod dev` su macOS/Linux:** provato solo con test sintetici; verificare l'avvio del player e il riavvio su modifica con un pacchetto reale.
- [ ] **Verifiche reali** (la vista DLC & Mods è nel template; il job `mods` della CI Windows prova un DLC e una mod di prova sul pacchetto; manca roves-action): `core/relaunch` sui tre sistemi (macOS: avvio del binario interno al bundle), DLC grandi (tempo dello SHA-256 all'avvio: valutare una cache per dimensione e data nel profilo), mod con `main` caricata da un gioco Pixi'VN reale.
- [ ] **Packmaster "Mods & DLC" con la sidecar reale:** la schermata è provata solo con test unitari (sidecar 0.6 non ancora pubblicata quando è stata scritta); provarla con la release.
- [ ] **Steam Workshop (rinviato):** iscrizione alle mod tramite UGC di steamworks-rs.
- [ ] **Bug npm 10 con vitest 4.1 ([npm/cli#8261](https://github.com/npm/cli/issues/8261)):** `npm install` va in crash ("reading 'edgesOut'", arborist `#loadPeerSet`), anche npm 10.9.11 di Node 22 LTS. I progetti di `roves mod create` usano `.npmrc` con `legacy-peer-deps=true` e `vite` esplicito (roves-cli 0.6.1). Ricontrollare in quale versione npm lo corregge e, quando npm 10 non sarà più rilevante, togliere l'aggiramento.

## Android: integrazione con Google Play — da implementare

In `main` non risultano SDK o bridge per Google Play Games Services, Billing o
Play Asset Delivery. La presenza di `google()` nei repository Gradle serve a
risolvere dipendenze e non costituisce un'integrazione Google Play.

- [ ] **Pubblicazione:** aggiungere output Android App Bundle (`.aab`) nel percorso `mach bundle`, mantenendo l'APK per test/sideload. Gestire application ID per gioco e versionCode/versionName espliciti: oggi il modulo usa `org.servo.servoshell` e una versione del motore.
- [ ] **Configurazione release:** collegare upload key/Play App Signing al flusso documentato; verificare firma reale, aggiornamento di una versione installata e gestione delle credenziali in CI. Controllare i requisiti target SDK e delle librerie native richiesti al momento della pubblicazione, senza fissare nel TODO requisiti che cambiano nel tempo.
- [ ] **Play Games Services:** integrare autenticazione/stato del giocatore, obiettivi e classifiche tramite SDK Android nativo e un bridge asincrono per il gioco web; configurare ID, certificati e account di test. Definire comportamento offline, annullamento ed errori.
- [ ] **Salvataggi cloud Google Play:** integrare Saved Games se previsto per il gioco; definire conflitti tra dispositivi, metadati/versioni e recupero offline. Non presumere che i salvataggi Steam Cloud offrano già un backend Android equivalente.
- [ ] **Acquisti in-app, opzionali:** aggiungere Play Billing per i giochi che lo richiedono, con catalogo/configurazione per gioco, ripristino degli acquisti, gestione pending/cancellazioni e verifica/acknowledgement delle transazioni. Definire quali operazioni richiedono un backend del gioco.
- [ ] **Asset grandi, opzionali:** integrare Play Asset Delivery con contenuti install-time/fast-follow/on-demand; collegare disponibilità, progresso, errori e percorsi degli asset al loader. Non confondere asset pack Android con gli archivi tar/zstd desktop.
- [ ] **Distribuzione di test:** documentare Play Console e provare una release su un track di test e un dispositivo reale. La pubblicazione automatica tramite Developer Publishing API è un passo successivo configurabile; non attivarla automaticamente nei workflow esistenti.
- [ ] **API e strumenti esterni:** esporre configurazione e capability in `roves-api`, `roves-action` e Packmaster con interventi dedicati nei rispettivi repository; assenza dei servizi deve produrre uno stato non disponibile prevedibile.

Riferimenti ufficiali: [Android App Bundle](https://developer.android.com/guide/app-bundle),
[Play Games Services](https://play.google.com/console/about/playgamesservices/),
[Play Billing](https://developer.android.com/google/play/billing),
[Play Asset Delivery](https://developer.android.com/guide/playcore/asset-delivery),
[Publishing API](https://developers.google.com/android-publisher).
Le funzionalità opzionali non sono prerequisiti universali per pubblicare un gioco.

### Decisione API Google Play — libreria opzionale

- [ ] Realizzare il supporto Google Play come libreria separata, integrata nella libreria API JavaScript (`roves-api`), senza renderlo una dipendenza obbligatoria del core Roves. Nome del pacchetto da definire.
- [ ] Dichiarare il pacchetto Google Play in `peerDependencies` della libreria API, con `peerDependenciesMeta["<pacchetto-google-play>"].optional = true`. Il gioco installa esplicitamente il pacchetto solo quando vuole utilizzare l'integrazione. Non aggiungerlo alle dipendenze obbligatorie.
- [ ] Usare import/entry point opzionali: importare il core API senza il pacchetto Google Play deve funzionare e non deve caricare il modulo Google. Un peer opzionale da solo non rende sicuro un import statico obbligatorio.
- [ ] Implementare il backend Android con SDK ufficiale Google in Kotlin e bridge asincrono verso JavaScript, senza introdurre un wrapper Rust/JNI salvo una necessità concreta di logica condivisa.
- [ ] Rendere l'integrazione Android disabilitata per default e abilitabile nel packaging; aggiungere SDK Gradle e configurazione Google soltanto alle build che la richiedono. Le dipendenze native Gradle non sono peer dependency npm.
- [ ] Esporre un contratto coerente nello stile con Steam: disponibilità, stato autenticazione/profilo, obiettivi e classifiche; distinguere servizio assente, utente non autenticato, annullamento ed errore. API asincrone con comportamento documentato anche fuori da Android.
- [ ] Mantenere Play Billing un modulo separato e opzionale. Verificare installazione/build del core senza integrazione e del gioco con pacchetto e backend Google abilitati.

Questa decisione specifica la voce Google Play sopra; l'implementazione della
libreria API richiede un intervento nel suo repository, non viene effettuata da
questo aggiornamento del TODO dell'engine.

## iOS: Game Center e API opzionale — da implementare

- [ ] Integrare Game Center tramite il framework ufficiale GameKit, con backend Swift e bridge asincrono verso JavaScript nella WKWebView. Non introdurre un wrapper Rust salvo una necessità concreta di logica condivisa.
- [ ] Realizzare una libreria JavaScript Game Center separata (nome da definire), collegata a `roves-api` come `peerDependencies` con `peerDependenciesMeta["<pacchetto-game-center>"].optional = true`. Il gioco installa il pacchetto esplicitamente; il core API deve funzionare senza di esso, evitando import statici obbligatori.
- [ ] Rendere l'integrazione disabilitata per default e attivabile nel packaging iOS. Aggiungere capability/entitlement Game Center e configurazione del progetto soltanto quando richiesti; documentare configurazione degli ID in App Store Connect.
- [ ] Esporre disponibilità, stato autenticazione/profilo giocatore, obiettivi e classifiche con API asincrone coerenti nello stile con Steam e Google Play. Gestire utente non autenticato, annullamento, errori e uso fuori dalla piattaforma supportata.
- [ ] Valutare salvataggi GameKit con requisiti iCloud/capability appropriati, sincronizzazione tra dispositivi, conflitti, versioni e funzionamento offline; mantenere distinto il salvataggio locale dal backend cloud.
- [ ] Valutare matchmaking e multiplayer GameKit come estensione opzionale successiva, se richiesti dai giochi.
- [ ] Implementare acquisti in-app tramite StoreKit in un modulo separato e opzionale, con verifica delle transazioni, ripristino e gestione degli stati di acquisto.
- [ ] Verificare build senza integrazione e build abilitata, autenticazione e funzionalità su dispositivi reali, con account/configurazione di test appropriati. Coordinare libreria API e strumenti di packaging nei rispettivi repository.

Riferimenti ufficiali: [Game Center](https://developer.apple.com/game-center/),
[GameKit](https://developer.apple.com/documentation/gamekit),
[StoreKit](https://developer.apple.com/documentation/storekit).
Questa voce aggiunge il lavoro al backlog; non implementa né abilita i servizi Apple.

## Epic Online Services: API opzionale — da implementare

- [ ] Realizzare l'integrazione EOS come libreria JavaScript separata (nome da definire), collegata a `roves-api` in `peerDependencies` con `peerDependenciesMeta["<pacchetto-eos>"].optional = true`. Il gioco installa esplicitamente il pacchetto; il core API deve funzionare senza di esso, evitando import statici obbligatori.
- [ ] Rendere il backend EOS disabilitato per default e abilitabile nel packaging. Includere SDK e librerie native soltanto nelle build che lo richiedono; iniziare dai target desktop Windows/macOS/Linux e verificare separatamente supporto e requisiti mobile.
- [ ] Valutare SDK ufficiale EOS tramite FFI Rust e wrapper mantenuti: verificare compatibilità, licenza, distribuzione dei binari, callback, gestione della memoria, inizializzazione/tick e arresto. Non presumere l'esistenza di un SDK Rust ufficiale.
- [ ] Configurare prodotto, sandbox, deployment e client policy nel Developer Portal. Distinguere autenticazione Epic Account Services e identità EOS Connect/Product User ID, scegliendo il flusso richiesto dal gioco; non distribuire credenziali privilegiate o segreti del backend nel bundle.
- [ ] Esporre disponibilità, autenticazione/stato giocatore, obiettivi, statistiche e classifiche con API asincrone coerenti nello stile con Steam, Google Play e Game Center. Documentare capability effettive e gestire servizio assente, offline, annullamento ed errori.
- [ ] Integrare Player Data Storage come backend cloud opzionale, con quote, versioni, conflitti tra dispositivi e recupero offline; preservare i salvataggi locali e mantenere distinti i backend Steam/Google/Apple/EOS.
- [ ] Valutare lobby, sessioni, matchmaking, P2P e voce come estensioni opzionali successive, secondo le esigenze dei giochi.
- [ ] Mantenere distinta l'integrazione EOS dalla distribuzione e dalle funzionalità commerciali dell'Epic Games Store: non rendere la pubblicazione nello store un prerequisito dell'API.
- [ ] Verificare build del core senza EOS e build abilitata, caricamento delle librerie distribuite, callback/lifecycle, autenticazione con account di test, obiettivi/classifiche e conflitti cloud. Coordinare libreria API e strumenti di packaging nei rispettivi repository.

Riferimento ufficiale: [Epic Online Services](https://dev.epicgames.com/docs/epic-online-services/eos-overview).
Questa voce pianifica l'integrazione opzionale; non introduce SDK o funzionalità runtime.

## Mobile: completare il percorso applicativo

- [ ] **iOS:** contenitore e packaging completi, firma/archive/export, icone e metadati per gioco, test su simulatori/dispositivi. Il contenitore WKWebView (PR #7, unita il 13 settembre 2026) carica file locali: restano origine stabile, fetch/moduli, routing e storage compatibili con i giochi reali.
- [ ] **Bridge mobile Roves:** definire capability e contratti asincroni per salvataggi, servizi store e funzionalità native; evitare di presumere che `game://`, `steam:` e i protocolli desktop esistano automaticamente nelle WebView.
- [ ] **Verifiche Android aperte:** firma release effettiva; bundling su Windows; caricamento di routing, asset assoluti, moduli e storage su dispositivo; pausa/ripresa, rotazione, fullscreen, audio e gamepad. Il codice presente e una build debug riuscita non chiudono questi test.
- [ ] **iOS su dispositivo/simulatore reale:** mai verificato — nessun macOS/Xcode/simulatore/dispositivo disponibile in nessuna sessione finora. Il codice (`App.swift`) è stato riletto riga per riga contro gli stessi bug trovati su Android (URL di boot, logica di fallback) e non li ha — carica già la radice nuda `game://content/`, fallback con vero `FileManager.fileExists` — ma resta un'analisi statica, mai confermata su un device/simulatore reale. Fare lo stesso test fatto su Android (build reale via `roves-action`'s `ios: 'true'` o `support/ios/bundle.py`, avvio su device/simulatore reale, ispezione con Safari Web Inspector).
- [ ] **Manifest residuo:** definire quali campi hanno un equivalente mobile sensato (`background_color`, display, lingua ed entry point) e testarli. Name/short_name/orientation, candidati manifest e risoluzione icona sono già presenti: non reimplementarli. Non reintrodurre la status bar contro il design precedente.

## Desktop: prestazioni, contenuti e salvataggi

- [ ] **Salvataggi locali robusti:** le scritture sono già atomiche (host API, `tempfile` + rename); restano backup/recupero, schema/versioni e migrazioni.
- [ ] **Steam Cloud nel player CEF:** c'era nella shell Servo, non nel player CEF. Valutare prima Steam Auto-Cloud (configurazione su Steamworks della cartella `saves` del profilo, nessun codice) e solo se serve la Remote Storage API; definire conflitti, quota e offline senza perdere il salvataggio locale.
- [ ] **Steam avanzato, opzionale:** valutare classifiche e ulteriori servizi richiesti dai giochi. Obiettivi, statistiche, DLC e overlay sono già implementati: concentrare il backlog sulle capability mancanti e sui test con il client Steam reale.
- [ ] **Aggiornamenti contenuti, opzionali:** progettare aggiornamento/versionamento dei contenuti senza ricreare sempre il bundle, con integrità, rollback e coerenza della cache. Decidere prima se serve un updater completo o basta il meccanismo di aggiornamento della piattaforma store.

### Prestazioni del player CEF

Vedi il [backlog prestazioni](docs/ROVES_PERFORMANCE.md) per le misure e gli interventi ancora aperti.

## Dipendenze, release e manutenzione

- [ ] **Grafo desktop effettivo:** controllare feature e duplicazioni del target scelto prima di rimuovere dipendenze o deduplicare major incompatibili; non trattare tutto il lockfile workspace come contenuto del binario.
- [ ] **Matrice di regressione:** aggiungere/verificare smoke test delle app confezionate con routing, JS, storage, salvataggi, grafica, audio e API native; separare test della build, test della firma e test sul dispositivo.
- [ ] **Contenuto impacchettato su macOS/Linux:** la CI ordinaria prova gli archivi solo su Windows (lettore condiviso, test unitari ovunque). Alla prossima release verificare dal pacchetto roves-action (impostazioni di default) che il gioco parta dagli archivi anche su macOS e Linux (log `gate: game content`), e misurare su hardware reale avvio, p95/p99 dei frame e accesso agli asset rispetto ai file sciolti.
- [ ] **cef-rs / download-cef — file dei pacchetti:** `download-cef` 3.0.1 scarta `LICENSE.txt` della distribuzione CEF ma conserva `CMakeLists.txt`, `archive.json` e `CREDITS.html`, e i bundler `build_util` (Windows/Linux) copiano ogni file di primo livello, inclusi quelli solo di build. Oggi i nostri bundler li rimuovono, spostano `CREDITS.html` in `licenses/` e usano `resources/licenses/CEF-LICENSE.txt` (2026-11-27). Aprire issue/PR upstream (bundler: solo file di runtime; download-cef: conservare `LICENSE.txt`) e togliere il nostro codice quando una release lo corregge.
- [ ] **Windows Defender: falso positivo `Trojan:Win32/Bearfoos.A!ml` (rinviato, 2026-12-01).** Dalle firme 1.463.544.0 (30/11/2026) Defender mette in quarantena il `play.exe` a cui roves-cli applica l'icona di `visual-novel-template` (`public/icon.png`, ICO a 7 dimensioni). Anche v0.9.2 e il pacchetto CI del 29/11 sono colpiti, quindi non dipende da una modifica di Roves. `play.exe` originale, icona Roves, `favicon.ico` o la stessa icona con meno dimensioni risultano puliti: è un modello ML, cambiare la generazione dell'icona non è una soluzione. Da fare: (1) segnalazione del falso positivo sul [modulo Microsoft](https://www.microsoft.com/wdsi/filesubmission) dall'account dell'utente (campione = release v0.9.3 + quell'icona, SHA-256 `cab1d710d30b8162caea7c360c65fecbd940fb3298bcee02f0caaffa27d364c0`, riproducibile con `generateIco` + `setExeIcon` di roves-cli 0.7.0); (2) firma Authenticode dopo il cambio icona (che invalida qualsiasi firma precedente): opzione `--sign` in roves-cli tramite [jsign](https://github.com/ebourg/jsign) (Apache-2.0, multipiattaforma, PFX/PKCS#11/Azure Artifact Signing; richiede Java) e input Azure Artifact Signing in roves-action, avviso in wiki/Packmaster sui pacchetti non firmati; (3) valutare un certificato DRincs per firmare lo shell in `release.yml` e una modalità di roves-cli che lascia `play.exe` intatto (icona solo nella finestra), a costo dell'icona del file.
- [ ] **Developer signing of the final game (deferred, 2026-12-13).**
  After bundling, the game developer signs the final customized game with their own
  publisher identity; Roves does not sign games for them.
  - Windows: Authenticode on `play.exe` after roves-cli's icon patch (which invalidates
    any earlier signature) and before building the installer; then sign the installer.
  - macOS: sign the nested code (CEF framework, helpers, dylibs), then the final `.app`
    after every resource change (icon, `game/`, `steam_appid.txt`). A ZIP cannot be
    stapled: submit the ZIP for notarization, staple the enclosed `.app` and re-zip it;
    for a `.dmg`, notarize and staple the final `.dmg`.
  - Not implemented: no signing options or credentials in Roves, roves-cli,
    roves-action or Packmaster yet.
  - Publisher identity for Roves' own artifacts (Packmaster, shells), user decision
    2026-12-13: prefer the project name **Roves**; where a provider requires a single
    legal identity, use the shared **DRincs Productions** account. Pending verification
    of what each provider (Authenticode CA / Azure Artifact Signing, Apple Developer ID)
    accepts.
- [ ] **Console:** definire priorità e feasibility per i target roadmap prima di considerarli supportati; implementazioni e validazione richiedono gli SDK e ambienti appropriati.

## Regola per chiudere i punti

Distinguere sempre **implementato**, **verificato** e **proposto in PR**. Un punto
si chiude con evidenza pertinente al comportamento finale, poi va rimosso da questo file
(il dettaglio va nel messaggio di commit e nel README del componente).


## Link e navigazione: approfondire la compatibilita nel documento unico

- [ ] Valutare come giochi e librerie usano link HTML ordinari e router: frammenti,
  query, path relativi/assoluti, link dello stesso origin e link esterni. Un href che
  cambia query/path senza intercettazione SPA normalmente carica un nuovo documento,
  operazione bloccata da Roves. Il fix delle sole fixture non dimostra compatibilita
  generale e non autorizza una conversione automatica di tutti gli anchor nel motore.
- [ ] Definire contratti e prove per clic reale/sintetico, tastiera (Enter), Ctrl/Shift,
  tasto centrale, target=_blank, preventDefault e handler/router annidati. Distinguere
  History API, popstate e hashchange, ritorno avanti/indietro, stato e documento preservati.
- [ ] Documentare per gli sviluppatori quando usare un router/History API o un frammento,
  e che cosa viene bloccato. Valutare diagnostica piu chiara per i link interni bloccati
  senza alert modali, falsi successi o reset dello stato del gioco. Per gli esterni resta
  il browser di sistema solo dopo attivazione utente affidabile, mai apertura automatica.
- [ ] Confrontare librerie/router mantenuti e casi reali prima di introdurre un adattatore
  condiviso. Preservare sicurezza, document lifetime e policy prodotto; non allentare il
  blocco delle navigazioni complete solo per fare funzionare un link di prova.

## Player CEF: punti aperti

- [ ] **Uso delle risorse, seguito del 2026-12-29:** (1) provare `force_high_performance_gpu` su un portatile con due GPU, con e senza Steam (con Steam serve il CEF con Chromium roves.18); (2) CEF con PGO: misurato e adottato su Windows (`roves-package-pgo-windows-48`, `docs/ROVES_PERFORMANCE.md`); resta da fare per macOS e Linux, e da capire il +6% sulle chiamate WebGL; (3) CEF senza Chrome (`roves/content-bootstrap`): il primo pacchetto esegue visual-novel-template con 34 MB di RAM e 118 MB su disco in meno (`docs/ROVES_PERFORMANCE.md`); prima di adottarlo servono la conferma a schermo di tema scuro e testi (pacchetto 51), la misura della variante con PGO (`roves/package-content-pgo`), i font predefiniti per scrittura, Steam con overlay, vista fuori schermo, i test completi del player (host API, mod, MCP), poi macOS e Linux; (4) alla prossima release aggiornare wiki (scelta della GPU, costo di `--precompile-effects`) e README di roves-cli (i tempi citati erano quelli delle voci di base, tolte). **Aggiornamento 2026-12-30, 17:40:** senza Chrome + PGO + font (`roves-package-content-pgo-windows-53`) misurato: velocità alla pari, cartella 289 MB contro 419, 25-40 MB di RAM in meno, aspetto identico, vista fuori schermo a posto. **Adottato su Windows** (`roves-package-content-pgo-windows-54`, CI completa verde, provato sul PC). Linux: codice di CEF compilato, build completa in corso (run CEF 52826171960), poi gate Linux. macOS: dipendenze corrette (`69153160f`), in attesa di macchine GitHub (run 52826171495). Da valutare su entrambi: cifratura dei cookie con Keychain/Secret Service, oggi assente.
- [ ] **`debug.log` nella cartella del gioco (2026-12-31, blocca la release):** il CEF senza Chrome (`roves-package-content-pgo-windows-54`, mai pubblicato) scriveva i messaggi di console in `debug.log` accanto a `play.exe`, e su Linux su stderr (scoperto dal gate Linux, run 52946774562: clic e rotella contati due volte, input corretto). Causa: mancava l'equivalente di `InitChromeLogging`. Corretto nel fork CEF (`46a8308b7`: nessun log senza `--log-file` o `--enable-logging`); Windows risolto con `roves-package-content-pgo-windows-62` (CI 52982364445 verde; sul PC tre avvii del pacchetto della CI, 8 messaggi di console nel primo, nessun file nuovo nella cartella; primo avvio in assoluto con 1,1 GB di RAM libera: gioco visibile 28 s dopo il load-end, poi 1,1 s e 0,3 s). Linux: `roves-package-content-pgo-linux-63`, gate 52988159738 in corso. La CI Windows ora fallisce se un pacchetto contiene il log. **Non pubblicare la v0.10.5 con il pacchetto 54.**
- [ ] **Avvio lento (corretto in `2f55c98c4ee`, da confermare):** su un PC occupato il gioco partiva senza host API o con la schermata di errore, se il browser impiegava più di 10 s. Il difetto è nelle versioni pubblicate fino alla v0.10.4: includere nella prossima release e riprovare un avvio a freddo.
- [ ] **Schermo intero e memoria della finestra (2026-12-30, richiesta utente):** fatto nei tre player (`window_state.rs`): `requestFullscreen()` ora ingrandisce la finestra; dimensione, posizione, ingrandita e schermo intero tornano al riavvio, già dalla schermata iniziale. Provato su Windows (GTX 1050, un monitor) con visual-novel-template: pulsante del gioco, riavvio a tutto schermo senza finestra piccola, posizione, dimensione e ingrandita. Da provare su macOS e Linux reali, con più monitor e con l'overlay di Steam a tutto schermo; wiki (`player.mdx`) con la prossima release. Nessun tasto del player per lo schermo intero (F11, Alt+Invio): scelta dell'utente.
- [x] **Avvio con lo schermo spento (2026-12-30):** la causa del gioco fermo sulla schermata iniziale non era una finestra che copriva il player (provato: parte comunque), ma quasi certamente lo schermo spento: Chromium considera nascosta ogni finestra con schermo spento o sessione bloccata. Provato con CEF PGO: `document.hidden` a schermo spento, visibile al primo controllo dopo la riaccensione e schermata iniziale chiusa subito. Comportamento corretto, nessuna modifica. Nelle prove automatiche tenere lo schermo acceso.
- [ ] **Lingua del sistema (2026-12-30):** `navigator.language` è `en-US` anche su Windows in italiano, con ogni CEF, quindi un gioco tradotto non sceglie la lingua del giocatore. Il player non imposta `accept_language_list` né `locale`: ricavarla da SDL (`SDL_GetPreferredLocales`) su tutte le piattaforme; decidere se vale anche per i giochi già pubblicati, che cambierebbero lingua da soli.
- [ ] **Filmati MP4 con H.264/AAC (2026-12-29, richiesta utente):** gli MP4 comuni funzionano in Chrome ma non nel player (errore media 4), e nemmeno l'audio AAC (`.m4a`), perché il nostro CEF è compilato senza codec proprietari. Provato sul player: vanno WebM VP8/VP9, MP4 con AV1+Opus, MP3 e FLAC. Da fare: (1) chiarire licenze e brevetti di H.264 e AAC per chi distribuisce Roves e per chi pubblica un gioco: decisione dell'utente, prima di ogni build pubblica; (2) se sì, `proprietary_codecs=true` e `ffmpeg_branding="Chrome"` nel fork CEF, misurando la dimensione di `libcef.dll` e provando la decodifica hardware; (3) valutare i decoder del sistema operativo (Media Foundation, VideoToolbox) al posto di quelli inclusi; (4) in alternativa, o nel frattempo, avviso o conversione automatica in WebM in roves-cli (`roves bundle`), da decidere anche per roves-action e Packmaster; (5) aggiornare wiki ("Video and audio formats") e README del player.
- [ ] **CEF con ThinLTO (2026-12-29, richiesta utente):** ottimizzazione tra file diversi, attiva nelle build ufficiali di Chrome e CEF (`use_thin_lto`, di norma con `is_official_build=true`) e spenta nelle nostre. Da fare dopo la misura del PGO, per sapere quanto aggiunge da sola. Ostacolo: la generazione del codice passa al link finale, che non sta in un runner GitHub gratuito (`roves/README.md` del fork CEF). Strade: il PC potente dell'utente come runner self-hosted (`cef-build`, circa 100 GB liberi), un runner a pagamento, oppure dividere tra i blocchi il lavoro di ThinLTO. Misurare contro il pacchetto PGO: CPU, P95/P99, RAM, dimensione di `libcef.dll`, tempo di build.

Il player è pubblicato nelle release v0.9.0 e v0.9.1 sui tre sistemi (standard, Steam, MCP).
Dettagli nei README di `support/cef-windows-player`, `support/cef-macos-gate`,
`support/cef-linux-gate`; prestazioni nel [backlog prestazioni](docs/ROVES_PERFORMANCE.md).

- [ ] **Prove su hardware reale (mai fatte in CI, che non ha GPU):**
  - Windows con GPU (GTX 1050): rilascio della schermata di avvio, input, icona in Esplora risorse e barra delle applicazioni, salvataggio che sopravvive al riavvio, seconda istanza (exit 6), display al 150%.
  - Mac reale: frame IOSurface -> Metal, Cmd+Q e pulsante rosso, tastiera non US, tasti morti/IME, HiDPI, audio, icona nel Dock.
  - Desktop Linux con GPU (Intel/Mesa su X11/Xwayland): import DMA-BUF e frame mostrati; AMD/RADV atteso `IMPLICIT_MODIFIER` sulla riga wgpu-29.
  - PC senza GPU: fallback software (`OnPaint`).
  - Client Steam reale: overlay provato su Windows (2026-12-28); restano proprietà dei DLC, obiettivi con un App ID proprio, macOS e Linux.
  - Bridge MCP con un client MCP reale su un gioco vero, sui tre sistemi.
  - Link esterni con un browser di sistema reale (la fixture Windows non clicca link).
- [ ] **Fork temporaneo di welding** (`support/vendor/wgpu-weld`, `ROVES_PATCHES.md`): aprire su merely-made/wgpu-weld issue e PR per il fallback software `OnPaint` e per il veto delle navigazioni del main frame (testi pronti in `ROVES_PATCHES.md`), registrare qui i link; a ogni release di welding ricontrollare e tornare alla dipendenza pubblicata appena entrambe le modifiche sono incluse. Misurare il costo CPU dell'upload software.
- [ ] **Segnalazioni upstream a welding:** `cef/accelerated_osr` porta nel grafo un wgpu 30 inutilizzato; `OnContextCreated`/`extra_info` non esposti all'host (servirebbero per il marker di pagina senza bootstrap `about:blank`).
- [ ] **Finestra diretta (`--roves-view`, default in tutti i pacchetti Windows dal 2026-12-28, Steam compreso):** provare più monitor con scala o frequenza diverse; macOS e Linux su hardware reale prima di accenderla lì; quando è il default ovunque, togliere il percorso offscreen. Proporre a welding la modifica 8 (`ROVES_PATCHES.md`). Con il client Steam vero la chiusura dopo aver aperto l'overlay è pulita; con l'emulatore GSE (`release-2026_09_27`) il processo va spesso in crash all'uscita, dentro l'emulatore; ricontrollare a ogni suo aggiornamento e segnalarlo a gbe_fork.
- [ ] **macOS, rallentamento dei programmi in secondo piano:** su Windows il player rifiuta sempre il rallentamento del suo processo (2026-12-28); verificare su un Mac reale se App Nap o la coalescenza dei timer toccano il player e, nel caso, usare `NSProcessInfo.beginActivity`.
- [ ] **macOS/Linux, decisioni di distribuzione:** firma e notarizzazione del `.app` (e della dylib Steam); keychain reale o `--use-mock-keychain`; App Translocation; `--password-store=basic` su Linux; Wayland nativo; Steam Linux Runtime (pressure-vessel, sandbox setuid); integrazione desktop Linux (`.desktop`, icone hicolor); IME in composizione.
- [ ] **CEF, begin frame esterni:** `SendExternalBeginFrame` usa l'ora di arrivo sul thread UI e dichiara sempre 60 Hz; corretto nel nostro fork (`DRincs-Productions/cef`, `4a077fd4e`). Aprire l'issue su chromiumembedded/cef (il PAT disponibile è in sola lettura), registrare qui il link e togliere la modifica quando una versione ufficiale lo corregge.
- [ ] **macOS/Linux, ritmo dei frame:** `support/cef-macos-gate` e `support/cef-linux-gate` restano a 60 fps fissi con il timer di CEF. Portare la frequenza del monitor (`CefSurfaceConfig::frame_rate`, `set_frame_rate`), poi valutare il ritmo unico di Windows (servono i pacchetti CEF con `4a077fd4e` e prove su hardware reale).
- [ ] **MCP, da decidere:** server Rust (`rmcp`) per togliere il requisito Node; strumento screenshot (`request_snapshot_png` di welding).
- [ ] **cef-rs — parametri struct di uscita (2026-12-09):** in `cef` 154.5.0 (e ancora in 156.7.0) i wrapper generati come `ImplTaskManager::task_info(id, Some(&mut TaskInfo))` passano a CEF una copia temporanea della struct e non la ricopiano nel parametro: il chiamante legge sempre i valori di default (id 0, tipo sconosciuto, titolo vuoto). Trovato dal gate MCP `get_processes`; `processes.rs` chiama direttamente `get_task_info` del C API. Issue upstream (tauri-apps/cef-rs) da aprire: in questa sessione non c'è un token con permessi di scrittura né `gh`. Togliere il workaround quando una release lo corregge.
- [ ] Ricontrollare a ogni salto di versione il pin `cef =154.5.0` del player rispetto alle release di cef-rs e di welding.
- [ ] **Pacchetto più leggero: CEF ridotto alle parti che servono (2026-12-01, richiesta utente).** Oggi il pacchetto Windows senza gioco occupa circa 435 MB, di cui `libcef.dll` 277 MB (build ufficiale CEF, monolitica: non si possono togliere moduli da una build già compilata), `locales/` 49 MB, `dxcompiler.dll`+`dxil.dll` 26 MB. Valutare: (1) senza ricompilare, distribuire solo i file `locales/` necessari, verificando prima l'effetto su `navigator.language` e sulle stringhe dei controlli nativi (validazione form, selettori data); (2) una build CEF/Chromium nostra con argomenti GN che escludono ciò che un gioco non usa (PDF, stampa, estensioni, codec non necessari), misurando il guadagno reale su `libcef.dll` e il costo (ore di build per piattaforma, runner grandi, ricompilazione a ogni aggiornamento di sicurezza CEF). Il punto (2) contrasta con la regola di AGENTS.md che vieta checkout di Chromium nel repository e nella CI: serve una decisione esplicita dell'utente prima di iniziarlo. Aggiornamento 2026-12-02: l'utente ha deciso il fork (checkout in `D:\roves-cef`, backlog in `chromium/src/TODO.md`); prima funzionalità concreta oltre alla riduzione: precompilare le pipeline Graphite del gioco da chiavi Skia registrate (`fPipelineCachingCallback` + `PrecompileContext::precompile`), che risolve in modo esatto lo scatto alla prima apertura di una schermata (diagnosi nel README del player). Aggiornamento 2026-12-02: implementata nel fork di Chromium (`gpu: record and precompile Graphite pipeline keys for Roves`, switch `--roves-record-pipeline-keys` e `--roves-precompile-pipeline-keys`, Skia non modificato), non ancora compilata né misurata; passi successivi (player, roves-cli, set di base, macOS) in `chromium/src/TODO.md` del fork. Da misurare anche senza fork la funzione Chromium esistente `SkiaGraphiteSmallPathAtlas` (`min_path_size_for_msaa`), che disegna i tracciati piccoli senza tassellatura MSAA.
- [ ] **Chromium upstream — animazioni filtro con `blur(0)` (2026-12-11):** la correzione del fork (modifica 15, `compositor_animations.cc`: blur e drop-shadow nulli non bloccano il compositor) risolve l'animazione persa alla prima apertura dei dialog shadcn/ui. Su `main` di Chromium il difetto c'è ancora; issue aperta dall'utente: https://issues.chromium.org/issues/595842466; CL in revisione (2026-12-12, reviewer flackr e kevers): https://chromium-review.googlesource.com/c/chromium/src/+/8962410. Branch locale della CL in `D:\roves-cef\upstream-cl` (clone parziale: aggiornare la CL con la REST API di Gerrit, perché `git push`/`git cl upload` da quel clone provano a scaricare o inviare tutto l'albero). Bozza di issue e di CL in `ROVES_CHANGES.md` del fork, sezione 15. Chromium accetta solo CL Gerrit, firmate con l'account Google e il CLA di chi le invia: serve l'utente. Registrare qui i link e togliere la modifica dal fork quando una release di CEF la include.
- [ ] **Da valutare in futuro: [Ultralight](https://ultralig.ht/) come motore leggero (2026-12-01, richiesta utente).** WebKit (Safari ~16.4) con renderer GPU proprio, un solo processo, molta meno RAM di Chromium, anche su console. Esito della prima valutazione (documentazione v1.4.1 e homepage v2.0, nessuna prova): oggi non esegue Pixi'VN né la maggior parte dei giochi web senza modifiche, perché mancano WebGL 1/2 (e WebGPU), Web Audio, `getImageData`, `text-shadow`, trasformazioni 3D, `alert`/`confirm`, fullscreen; IndexedDB non documentato; `<audio>`/`<video>` solo dalla 2.0 (VP9/Opus). Licenza proprietaria per sviluppatore del gioco (gratis sotto 200.000 $ ma senza JIT né WebAssembly; Indie 395 $/titolo, Pro 4.500 $/titolo); solo WebCore è LGPL, il renderer UltralightCore è chiuso, quindi un fork completo non è possibile. Colmare le API mancanti con binding nostri (es. [`web-audio-api`](https://github.com/orottier/web-audio-api-rs) per l'audio, WebGL sopra ANGLE/wgpu) è una riscrittura di parti di browser. Ricontrollare a ogni release maggiore di Ultralight se arrivano WebGL e Web Audio.
- [ ] **Lavori spostati da Chromium al player (2026-12-02, proposta approvata dall'utente; elenco completo nella sezione "Delegate to the Roves player" di `chromium/src/TODO.md` del fork).** Fatto, non ancora provato in CI: dialog JS (`alert`/`confirm`/`prompt`/`beforeunload`) e scelta dei file mostrati dal player con SDL3 (`page_dialogs.rs`, welding `handle_dialogs`, `ROVES_PATCHES.md` modifica 4); prima venivano annullati in silenzio. Opzioni Chromium per il documento unico (`game_rules::single_document_switches`: niente renderer di riserva né back/forward cache). Da fare: (1) provarli in CI e su hardware reale (cliccare un `alert`, un `confirm`, un `<input type=file>`), misurare processi e RAM con e senza le opzioni; (2) `prompt` con campo di testo: overlay disegnato dal player; (3) aggiornare `sdl3` alla 0.22+ (correzione dei filtri e della cartella iniziale dei dialog file, vhspace/sdl3-rs#488) e passare i filtri `accept` della pagina; (4) avvisare il gioco degli errori di caricamento e dei crash (API messaggi del motore); (5) notifiche mostrate nel gioco da `roves-api`, poi Steam/sistema operativo; (6) accessibilità con AccessKit; (7) gamepad con SDL3 (serve un aggancio in Chromium). (8) **Download** gestiti dal player (2026-12-02, richiesta utente): oggi il player li rifiuta; con `<a download>` o un file generato dal gioco il player chiede dove salvare con la finestra di salvataggio di SDL3 (aggancio CEF dei download già presente in welding), poi si può togliere l'interfaccia download di Chrome dal fork. (9) **Selettori di dispositivi** (WebUSB, WebHID, Web Serial, Bluetooth; 2026-12-02, richiesta utente): l'interfaccia di scelta di Chrome non può comparire senza finestra, quindi oggi queste API non funzionano; il player mostra l'elenco dei dispositivi. Verificare se CEF offre un aggancio, altrimenti serve un piccolo aggancio in Chromium.
- [ ] **Schermata di avvio personalizzabile dal gioco (2026-12-01, richiesta utente).** `prepare()` di `@drincs/roves-api/startup` resta l'aggancio per lavoro del gioco sotto la schermata di avvio (non solo shader: caricamenti, inizializzazioni). Estenderla perché il gioco possa modificare la schermata di avvio nativa (es. testo/avanzamento della preparazione, immagine), definendo prima il contratto host API e cosa resta nativo per sicurezza e prestazioni; allineare macOS/Linux, roves-api, wiki e skill.
