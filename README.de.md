<p align="center"><img src="src-tauri/icons/128x128.png" width="96" alt=""></p>
<h1 align="center">M4B Easy Edit</h1>
<p align="center">Audioformat und Audioqualität von Hörbüchern im Format M4B ändern. Für Windows und Linux.</p>
<p align="center"><a href="https://github.com/ZcarecroW/m4b-easy-edit/releases/latest">Herunterladen</a> · <a href="README.md">English</a></p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="Das Fenster von M4B Easy Edit: links die geöffneten Hörbücher, rechts die Wahl von Audioformat und Qualität">
</picture>

## Was die App kann

- **Audioformat und Qualität.** Wähle ein Format und eine von vier Stufen, oder stell Bitrate, Kanäle und Abtastrate genau ein. Die App sagt vorher, wie groß
  die neue Datei wird.
- **Erst hören, dann umwandeln.** Spiel eine beliebige Stelle ab und schalte beim selben Wort zwischen Original und neuem Ton um.
- **Übliche Lautstärke.** Macht zu leise oder zu laute Bücher so laut wie andere Hörbücher (−18 LUFS), ohne zu verzerren.
- **Titel, Cover und Kapitel.** Angaben ändern, Kapitel verschieben, umbenennen, hinzufügen und entfernen. Der Ton bleibt dabei unberührt.
- **Viele Bücher auf einmal.** Öffne mehrere Dateien oder einen ganzen Ordner und gib allen denselben Ton.
- **Schnell.** Die App nutzt alle Kerne des Prozessors: Eine Stunde Hörbuch dauert auf einem PC von 2017 etwa 5 bis 25 Sekunden, je nach Format.

## Welches Format?

| Format | Gut für | Spielt auf | Eine Stunde in Stufe „Gut“ |
|---|---|---|---|
| **HE-AAC** | fast alles | fast allen Geräten und Programmen | 14 MB mono, 22 MB stereo |
| **AAC-LC** | sehr alte Geräte | allem | 29 MB mono, 43 MB stereo |
| **xHE-AAC** | die kleinsten Dateien, gemacht für Sprache | iPhone und iPad ab iOS 13, Android ab 9, Windows 11, Mac ab 10.15. **Nicht** in VLC und vielen anderen Playern am Computer | 11 MB mono, 14 MB stereo |

Die meisten Hörbücher spricht eine einzige Person: Da klingt Mono genauso gut und braucht weniger Platz. Umwandeln macht den Ton nie besser als das Original,
eine höhere Bitrate als die der Datei bringt also nichts.

Die App liest Bücher mit AAC, HE-AAC, xHE-AAC, ALAC, FLAC und MP3. Kopiergeschützte Dateien kann sie weder abspielen noch umwandeln.

## Was sie verspricht

- **Das Original ist sicher.** Das neue Buch wird vollständig geschrieben und geprüft, bevor irgendetwas anderes passiert. Wenn du nichts anderes sagst, ist es
  eine neue Datei neben dem Original. Lässt du das Original ersetzen, kommt es in den Papierkorb.
- **Nichts wird aus Versehen umgewandelt.** Der Ton bleibt genau, wie er ist, bis du ein Format wählst.
- **Was die App nicht kennt, behält sie.** Angaben, die andere Programme in die Datei geschrieben haben, bleiben erhalten.
- **Deine Bücher bleiben bei dir.** Kein Konto, keine Statistik. Die App fragt nur GitHub nach Updates, und das kannst du abschalten.

## Installieren

**Windows 10 oder 11** (64 Bit): Lade `…_x64-setup.exe` von der [neuesten Version](https://github.com/ZcarecroW/m4b-easy-edit/releases/latest). Administratorrechte
sind nicht nötig. Windows sagt vielleicht, es habe deinen PC geschützt, weil das Programm nicht mit einem bezahlten Zertifikat signiert ist: „Weitere
Informationen“, dann „Trotzdem ausführen“.

**Linux** (64 Bit, ab Ubuntu 22.04 oder Debian 12):

| Datei | So geht es |
|---|---|
| `.AppImage` | ausführbar machen (`chmod +x`) und starten. Aktualisiert sich ohne Passwort. |
| `.deb` | `sudo apt install ./…_amd64.deb` |
| `.rpm` | `sudo dnf install ./….x86_64.rpm` |

Woher eine Datei stammt, kannst du prüfen: GitHub baut sie aus dem Quellcode, den du hier siehst, und `gh attestation verify <Datei> -R ZcarecroW/m4b-easy-edit`
beweist es.

### Updates

„Nach Updates suchen“ im Menü oder von selbst: beim Start, alle 6 Stunden, täglich, wöchentlich oder nie, wie du es einstellst. Die App kann Updates auch ohne
Nachfrage laden und installieren; das tut sie dann, wenn du sie schließt (nicht bei `.deb` und `.rpm`: Dort fragt dein System nach dem Passwort). Jedes Update wird mit einem Schlüssel geprüft, der nicht auf GitHub liegt.

## Selbst bauen

[Rust](https://rustup.rs), Node LTS, [pnpm](https://pnpm.io) und ein C++-Compiler. Unter Linux auch die Pakete aus [ci.yml](.github/workflows/ci.yml).

```
pnpm install
pnpm tauri dev      # starten
pnpm check          # Lint, Build, Typen, Tests
pnpm test:e2e       # die echte App mit echten Dateien (Windows: nicht als Administrator)
```

Aufbau: [docs/architecture.md](docs/architecture.md), Entscheidungen: [docs/decisions.md](docs/decisions.md) (beides auf Englisch).

## Rechtliches

MIT-Lizenz, © 2026 ZcarecroW. Sie gilt nicht für:

- die AAC-Codecs in [vendor/fdk-aac](vendor/README.md): Fraunhofer FDK AAC, © Fraunhofer IIS, unter Fraunhofers eigener Lizenz. Du darfst sie nutzen und
  weitergeben, die Lizenz **umfasst aber keine Patente**. Wer den Code in einem eigenen Produkt verwenden will, sollte sie vorher lesen.
- die Symbole: [Nucleo](https://nucleoapp.com), © Nucleo.

Die Lizenzen von allem, woraus das Programm besteht, liegen neben ihm (`LICENCES.txt`) und [hier](src-tauri/LICENCES.txt).