<p align="center">
  <a href="https://runblank.com">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/blank-lockup-dark.svg">
      <img src=".github/assets/blank-lockup-light.svg" alt="blank" width="220">
    </picture>
  </a>
</p>

<p align="center">
  <strong>The AI workspace that starts blank and becomes the software your business runs on.</strong>
</p>

<p align="center">
  Open-source, local-first desktop workspace for macOS, Windows and Linux.<br>
  Built in Rust on GPUI with a private PostgreSQL database, native Excel, Word and PDF editors, your Gmail or Outlook, and your own Claude Code or OpenAI Codex plan.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/runblank/blank?style=flat-square&color=106ba5" alt="AGPL-3.0 License"></a>
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-141a18?style=flat-square" alt="Platforms: macOS, Windows, Linux">
  <a href="https://gpui.rs"><img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-141a18?style=flat-square" alt="Built with Rust and GPUI"></a>
  <img src="https://img.shields.io/badge/database-PostgreSQL-141a18?style=flat-square" alt="Database: PostgreSQL">
  <img src="https://img.shields.io/badge/AI-Claude%20Code%20%7C%20Codex-106ba5?style=flat-square" alt="AI: Claude Code and OpenAI Codex">
</p>

<p align="center">
  <a href="https://runblank.com">Website</a> ·
  <a href="https://runblank.com/docs">Docs</a> ·
  <a href="https://www.youtube.com/@runblank">YouTube</a> ·
  <a href="https://runblank.com/calculator">SaaS Cost Calculator</a> ·
  <a href="https://runblank.com/blog">SMB Research</a> ·
  <a href="https://runblank.com/#pricing">Pricing</a> ·
  <a href="#run-it-from-source">Run from source</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/blank-overview-dark.png">
    <img src=".github/assets/blank-overview-light.png" alt="Overview page in Blank showing key numbers, bar and line charts, stage share, and upcoming work" width="900">
  </picture>
</p>

<p align="center">
  <a href="https://youtu.be/iLq6ePMeW38">
    <img src=".github/assets/blank-film-poster.png" alt="Watch the 1:44 Blank launch film on YouTube" width="900">
  </a><br>
  <sub><a href="https://youtu.be/iLq6ePMeW38">Watch the launch film on YouTube (1:44)</a> · Animated overview of Blank's workflow</sub>
</p>

<details>
  <summary>More views: Gantt timeline and charts</summary>
  <br>
  <p align="center">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/blank-timeline-dark.png">
      <img src=".github/assets/blank-timeline-light.png" alt="Overview page in Blank showing a Gantt timeline with job dependencies alongside a monthly bar chart" width="900">
    </picture>
  </p>
</details>

> **Early beta.** Blank is under active development. Expect rough edges, and keep a copy
> of anything you cannot afford to lose.

## What Blank is

Blank is a desktop workspace for small businesses. It opens empty. You describe how your
business runs and the tools you use today, and your AI builds the workspace around it:
the lists, record sheets, boards, calendars, charts, pages and rules. You look around a
preview filled with example records, ask for changes, and approve it when it looks right.
There are no templates to pick, and nothing about a particular kind of business is
hardcoded into the app.

After that, Blank works like real software:

- **You look at your work directly.** Lists, record sheets, boards, calendars and charts
  are native screens you open and edit by hand. You never have to ask an AI just to see
  your data.
- **Excel, Word and PDF files open inside Blank.** Any row can attach files inside the
  workspace `files` folder, and Excel, Word and PDF files open and save in place inside
  Blank's window. Your AI can read and edit those files directly too. The editors are
  built from the open-source GridCraft, WordCraft and PdfCraft projects by the ArtCraft
  team.
- **You read and send email inside Blank.** Connect your own Gmail or Outlook. Each person
  sees only their own mailbox, and the owner cannot read anyone else's. When you email
  with someone in your records, your AI reads that thread and suggests the update on
  Today, such as a new date or phone number. It reads other threads only when you ask,
  and it cannot send an email. You press Send.
- **You hand work to the AI in one sentence.** Type what you want changed, or paste an
  email, a note or a CSV. The AI prepares the change and puts it on Today.
- **Nothing happens until you approve it.** Every change the AI prepares waits on Today,
  shows exactly what it will touch, and can be undone afterwards.
- **You bring your own AI plan.** Blank runs the AI you already pay for on your own
  computer. Both [Claude Code](https://www.anthropic.com/claude-code) and
  [OpenAI Codex](https://openai.com/codex) (ChatGPT) are supported today, and one AI plan
  covers the whole team.
- **Your data stays yours.** Every workspace is a standard PostgreSQL database (schema
  `org`) on your own computer. Any Postgres client can read, query or back it up directly.
  Blank is free and open source under AGPL-3.0.

## Status

| | |
|---|---|
| Platforms | macOS, Windows and Linux |
| AI | [Claude Code](https://www.anthropic.com/claude-code) and [OpenAI Codex](https://openai.com/codex) (ChatGPT). Blank installs them and starts sign-in for you. |
| Office files | Built-in Excel, Word and PDF editors, plus file attachments on rows. |
| Email | Gmail (with an app password) and Outlook (with Microsoft sign-in). New: run from source to use it today. It comes to the download with the next beta. |
| Account | A free Blank account. You sign in once in your browser. |
| Downloads | macOS, Windows and Linux at [runblank.com/download](https://runblank.com/download), or from [GitHub Releases](https://github.com/runblank/blank/releases). Run from source for what is newest. |

Blank is free to run locally on your own computer. For hosted team workspaces (Blank Cloud), done-for-you setup and current pricing, see [runblank.com/#pricing](https://runblank.com/#pricing) or estimate your stack in the [SaaS cost calculator](https://runblank.com/calculator).

## What Blank does not do yet

Blank keeps internal records, rules and files. Today it cannot:

- send SMS, chat messages or notifications, or send an email without you pressing Send
- take, refund or move money, or run payroll
- connect to outside apps other than your mailbox, or publish public web forms or customer portals
- run scheduled reminders, timers or recurring tasks by itself
- print, or open file types other than Excel, Word and PDF inside its own editors (rows can still hold any file)
- give other people their own sign-in on a Local workspace, or run on a phone or tablet

Keep your card processor, till, newsletter tool or payroll provider alongside Blank.

## Run it from source

Install [Rust](https://rustup.rs) (the stable toolchain; `rustup` reads `rust-toolchain.toml`) and the platform build tools for your OS:

- **macOS:** Xcode Command Line Tools (`xcode-select --install`)
- **Windows:** Visual Studio Build Tools (C++ workload / MSVC)
- **Linux (Debian/Ubuntu):**
  ```bash
  sudo apt-get update && sudo apt-get install -y \
    pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
    libxrandr-dev libxi-dev libgtk-3-dev libfontconfig1-dev libfreetype-dev \
    libgl1-mesa-dev mesa-vulkan-drivers
  ```

Then clone and run:

```bash
git clone https://github.com/runblank/blank.git
cd blank
cargo run
```

The first build takes a few minutes. The first start also downloads PostgreSQL for the
workspace, and opening an Excel, Word or PDF file downloads its editor on first use.

Then, in the window:

1. **Sign in.** Your browser opens. Create a free Blank account or sign in, and come back.
2. **Connect your AI.** Pick Claude Code or OpenAI Codex (ChatGPT). Blank installs it and
   starts sign-in for you.
3. **Describe your business.** Say what you do and what you want to track. Blank builds
   the workspace and opens a preview with example records. Look around, ask for changes,
   then approve it and take the tour.

Email is behind the envelope at the top right. Settings are behind the gear beside it, or `Cmd+,` (`Ctrl+,` on Windows/Linux).

To try Blank without touching your real workspace, point it at a separate folder:

```bash
BLANK_STATE_DIR=/tmp/blank-try cargo run
```

## How it is built

Blank is a native Rust desktop app on [GPUI](https://gpui.rs), with no web view. The
window talks to a small Blank server that owns the PostgreSQL database and runs the AI.
On your own computer the server runs inside the same program, started by the app.

```text
crates/
├── blank/              The desktop app: window, views, menus and key bindings
├── blank_ui/           The UI kit: every control is drawn here, GPUI ships none
├── blank_theme/        Light and dark colours and metrics
├── blank_core/         Plain Rust types shared by everything, no GPUI
├── blank_protocol/     What the app and the Blank server say to each other
├── blank_client/       The app's side of the protocol, and the browser sign-in
├── blank_server/       The Blank server: answers the app, runs turns, serves the AI's tools
├── blank_account/      The Blank account, its sign-in service and Blank Cloud
├── blank_agent/        One adapter per AI (Claude Code and OpenAI Codex)
├── blank_db/           The workspace's private PostgreSQL and everything read from it
├── blank_mail/         Gmail and Outlook: fetching, sending and sorting email
├── blank_update/       Finding, downloading and installing a newer Blank
├── blank_editors/      Downloading, launching and talking to the Excel, Word and PDF editors
└── blank_editor_wire/  Wire protocol between Blank and its editor programs
```

## Learn more on runblank.com

- [Documentation and getting started](https://runblank.com/docs/getting-started)
- [Small business SaaS cost calculator](https://runblank.com/calculator): compare 20 tools against Blank
- [Q4 2026 SMB software complaints study](https://runblank.com/blog/small-business-software-complaints-2026): 3,004 owners and 2,440 verified complaints
- [What happens when small businesses build software with AI (73 cases)](https://runblank.com/blog/small-businesses-building-software-with-ai)
- [Blank as an Airtable alternative](https://runblank.com/alternatives/airtable) and [Claude CRM guide](https://runblank.com/claude-crm)

## License

Blank is licensed under the [GNU Affero General Public License v3.0](LICENSE).
