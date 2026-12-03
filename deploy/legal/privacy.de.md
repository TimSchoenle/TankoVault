> **Dies ist ein Muster, kein Rechtstext.** Es existiert, damit eine frische Instanz mit einem
> funktionierenden `[legal]`-Abschnitt und einer darstellbaren Seite `/legal/privacy` startet.
> Ersetzen Sie jedes Wort davon durch eine Erklärung, die für Ihre Instanz geschrieben wurde — von
> Ihnen oder von einem Anwalt —, bevor sie jemand anderes nutzt. Die genannten Rechtsgrundlagen
> sind ein Ausgangspunkt für diese Prüfung, kein Ergebnis.

# Datenschutzerklärung

## Was diese Instanz über Sie speichert

Jeder Bereich nennt Zweck, Rechtsgrundlage (Art. 6 Abs. 1 DSGVO), Speicherdauer und Empfänger.
Bereiche mit dem Vermerk _exportiert_ sind in Ihrem Datenexport unter dem Namen in Klammern
enthalten.

### Konto

- **Was:** die E-Mail-Adresse und der Anzeigename, mit denen Sie sich registriert haben, sowie ein
  Hash Ihres Passworts. Das Passwort selbst wird nie gespeichert. _Exportiert (`profile`), ohne
  den Passwort-Hash._
- **Zweck:** Anmeldung und Kontakt zu Ihrem Konto.
- **Rechtsgrundlage:** Vertragserfüllung, Art. 6 Abs. 1 lit. b.
- **Dauer:** bis Sie Ihr Konto löschen.
- **Empfänger:** keine.

### Anmeldesicherheit

- **Was:** Ihre angemeldeten Sitzungen, damit Sie sie widerrufen können; registrierte Passkeys; ob
  die Zwei-Faktor-Anmeldung aktiv ist; und Ihre Wiederherstellungscodes. Deren geheime Teile
  (Sitzungs-Token, Passkey-Schlüssel, das Zwei-Faktor-Geheimnis, die Codes selbst) werden nie
  exportiert; der Export zeigt nur, wann sie angelegt und benutzt wurden. _Exportiert
  (`sessions`, `sign_in_sessions`, `webauthn_credentials`, `two_factor`, `recovery_codes`)._
- **Zweck:** Ihr Konto schützen und Ihnen die Verwaltung Ihrer Anmeldung ermöglichen.
- **Rechtsgrundlage:** Vertragserfüllung, Art. 6 Abs. 1 lit. b, und Sicherheit der Verarbeitung,
  Art. 32.
- **Dauer:** bis Sie die Sitzung oder den Zugang widerrufen oder Ihr Konto löschen. Der
  Sitzungsverlauf (`sign_in_sessions`) bleibt bis zur Löschung Ihres Kontos gespeichert,
  einschließlich beendeter Sitzungen und ihrer Verlängerungen.
- **Empfänger:** keine.

Kurzlebige Anmeldedaten (Links zum Zurücksetzen des Passworts und zur E-Mail-Bestätigung,
Anmelde-Challenges, Bestätigungen für sensible Aktionen, Zähler gegen Missbrauch) verfallen nach
Minuten bis Stunden. Solange sie gültig sind, sind sie Zugangsdaten und werden daher nicht
exportiert.

### Bibliothek

- **Was:** welche Serien Sie verfolgen, mit welchem Status, wie weit Sie gelesen haben, noch nicht
  zugeordnete Importe, Ihre bevorzugten Quellen und die Early-Access-Quellen, für die Sie sich
  entschieden haben. _Exportiert (`watchlist`, `read_progress`, `watchlist_import_pending`,
  `source_preferences`, `early_access_sources`)._
- **Zweck:** das ist der Dienst selbst: festhalten, was Sie lesen.
- **Rechtsgrundlage:** Vertragserfüllung, Art. 6 Abs. 1 lit. b.
- **Dauer:** bis Sie einen Eintrag entfernen oder Ihr Konto löschen. Ein offener Import wird
  entfernt, sobald er zugeordnet ist.
- **Empfänger:** keine, außer Sie verknüpfen einen externen Tracker (siehe unten).

### Benachrichtigungen

- **Was:** die Hinweise, die Ihnen diese Instanz geschickt hat, etwa zu neuen Kapiteln.
  _Exportiert (`notifications`)._
- **Zweck:** Sie über Änderungen an verfolgten Serien informieren.
- **Rechtsgrundlage:** Vertragserfüllung, Art. 6 Abs. 1 lit. b.
- **Dauer:** bis Sie Ihr Konto löschen.
- **Empfänger:** keine.

### Verknüpfte Tracker

- **Was:** die externen Konten, die Sie verknüpft haben (etwa AniList), die von dort gelesenen
  Einträge, Ihre Synchronisationseinstellungen pro Serie, Konflikte zwischen beiden Seiten und
  deren Auflösung sowie der Verlauf der Synchronisation. Zugriffstoken werden nie exportiert.
  _Exportiert (`linked_accounts`, `sync_remote_entries`, `sync_overrides`, `sync_conflicts`,
  `sync_history`, `sync_decisions`)._
- **Zweck:** Ihren Lesefortschritt mit den Trackern abgleichen, die Sie verknüpft haben.
- **Rechtsgrundlage:** Vertragserfüllung auf Ihren Wunsch, Art. 6 Abs. 1 lit. b.
- **Dauer:** bis Sie die Verknüpfung lösen oder Ihr Konto löschen.
- **Empfänger:** der verknüpfte Tracker erhält Ihren Lesefortschritt.

### Berechtigungen

- **Was:** zusätzliche Berechtigungen, die ein Betreiber Ihrem Konto erteilt hat. _Exportiert
  (`permissions`)._
- **Zweck:** festlegen, was Ihr Konto darf.
- **Rechtsgrundlage:** berechtigtes Interesse am sicheren Betrieb der Instanz, Art. 6 Abs. 1
  lit. f.
- **Dauer:** bis zum Widerruf oder bis Sie Ihr Konto löschen.
- **Empfänger:** keine.

### Prüfprotokoll

- **Was:** privilegierte und datenschutzrelevante Aktionen, die Sie ausgeführt haben: wann, was
  und mit welchem Ergebnis. Ob dabei Ihre IP-Adresse und Ihr Browser erfasst werden, ist eine
  Betreibereinstellung; _hier angeben, was gilt._ Einträge, die eine andere Person nennen, werden
  ohne diese Angabe exportiert. _Exportiert (`audit_entries`)._
- **Zweck:** Missbrauch erkennen und privilegierte Aktionen nachweisen.
- **Rechtsgrundlage:** berechtigtes Interesse an Sicherheit und Nachweisbarkeit, Art. 6 Abs. 1
  lit. f.
- **Dauer:** für den vom Betreiber konfigurierten Zeitraum; _hier angeben._ Das Löschen Ihres
  Kontos löscht diese Einträge nicht vorzeitig; sie nennen Sie danach nicht mehr.
- **Empfänger:** keine.

### Datenschutzanfragen

- **Was:** Auskunfts- und Löschanfragen, die Sie oder ein Betreiber für Sie gestellt haben, und
  deren Ergebnis. _Exportiert (`privacy_requests`)._
- **Zweck:** Ihre Anfrage beantworten und nachweisen, dass sie beantwortet wurde.
- **Rechtsgrundlage:** rechtliche Verpflichtung, Art. 6 Abs. 1 lit. c, mit Art. 12 und Art. 5
  Abs. 2.
- **Dauer:** über die Löschung Ihres Kontos hinaus, ohne Bezug zu Ihrer Person.
- **Empfänger:** keine.

### Einschränkungen und Widersprüche

- **Was:** welche Verwendungen Ihrer Daten Sie eingeschränkt (Art. 18) oder denen Sie
  widersprochen haben (Art. 21), seit wann, und wann und warum eine Einschränkung aufgehoben
  wurde. _Exportiert (`processing_restrictions`)._
- **Zweck:** damit jeder Teil dieser Instanz sie beachten kann.
- **Rechtsgrundlage:** rechtliche Verpflichtung, Art. 6 Abs. 1 lit. c, mit Art. 18, Art. 21 und
  Art. 5 Abs. 2.
- **Dauer:** bis Sie Ihr Konto löschen; eine aufgehobene bleibt als Nachweis, dass sie beachtet
  wurde.
- **Empfänger:** keine.

## Empfehlungen und das Profil dahinter

Diese Instanz erstellt aus Ihrer Bibliothek ein **Geschmacksprofil**, um Ihnen Serien zu empfehlen:
welche Tags, Autoren, Formate und Längen Sie bevorzugen, welche Sie zu meiden scheinen, und wie
stark. Es beruht auf dem, was Sie verfolgen, wie weit und wann Sie zuletzt gelesen haben, und was
Sie verworfen haben — auf nichts sonst. Es wird nicht weitergegeben, nicht verkauft und für keine
andere Entscheidung über Sie genutzt als die, welche Serien auf einem Regal erscheinen.

- **Rechtsgrundlage:** Vertragserfüllung, Art. 6 Abs. 1 lit. b: Empfehlungen sind Teil des
  Dienstes.
- **Dauer:** bis Sie Ihr Konto löschen.
- **Empfänger:** keine.

Das Profil ist automatisiert und ein Profiling im Sinne der DSGVO, daher gilt:

- **Sie können es einsehen.** `Konto → Geschmacksprofil` zeigt genau, was das System über Sie
  annimmt, in denselben Begriffen, die es intern verwendet.
- **Sie können es korrigieren**, indem Sie Ihre Bibliothek ändern oder eine Empfehlung verwerfen.
  Beides wirkt bei Ihrem nächsten Besuch.
- **Sie können es exportieren.** Es ist in Ihrem Datenexport enthalten
  (`recommendation_profile`, `recommendation_affinity`, `recommendation_feedback`,
  `recommendation_shelf`), zusammen mit den Werten pro Serie, aus denen es berechnet wurde.
- **Es verschwindet mit Ihrem Konto** und lässt sich jederzeit aus Ihrer Bibliothek neu
  berechnen — es enthält nichts, was Ihre Bibliothek nicht schon sagt.

Empfehlungen werden **nur aus Ihrer eigenen Bibliothek** berechnet. Diese Instanz vergleicht Sie
nicht mit anderen Lesern.

_Hat diese Instanz Empfehlungen abgeschaltet, gilt nichts davon und es wird kein Profil erstellt._

## Cookies und lokaler Speicher

Ein Cookie enthält Ihr Refresh-Token und hält Sie angemeldet. Darstellung und Sprache liegen im
lokalen Speicher Ihres Browsers und werden nirgendwohin gesendet.

## Dritte

- **Quellen** — Kapitelverzeichnisse ruft der Server ab, nicht Ihr Browser. Das Benutzen dieser
  Instanz macht Sie den Quellen also nicht bekannt; das Folgen eines Links dorthin schon.
- **Externe Tracker** — wenn Sie ein Konto wie AniList verknüpfen, wird Ihr Lesefortschritt dorthin
  übertragen. Das endet, sobald Sie die Verknüpfung lösen.

## Ihre Rechte

Sie können Ihre Bibliothek exportieren, eine Kopie aller zu Ihnen gespeicherten Daten verlangen und
Ihr Konto unter Konto → Datenschutz löschen. _Hier die Kontaktadresse für Anfragen nennen._

## Aufbewahrung

Mit dem Konto wird alles oben Genannte gelöscht, außer dem Prüfprotokoll und dem Nachweis Ihrer
Datenschutzanfragen; beide bleiben ohne Bezug zu Ihrer Person bestehen. Prüfprotokolle bleiben für
den vom Betreiber konfigurierten Zeitraum bestehen; _hier angeben._
