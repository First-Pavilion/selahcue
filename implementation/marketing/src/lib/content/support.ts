/**
 * Support (help centre) articles, at `/support/<category>/<slug>`.
 *
 * See `types.ts` for the honesty rules. Each article answers a question someone is likely
 * to have while running SelahCue, using the exact on-screen wording from the operator
 * console and controller app. Where a cause or fix comes from reading the code rather than
 * running it on hardware, the article is worded as "SelahCue does X" and not as a promise
 * about every network or machine.
 *
 * DELIBERATELY ABSENT: a "Licensing & Billing" category. Billing is not built (the webhook
 * route answers 501), so any article on subscriptions would be describing something that
 * does not exist. Activation, and what the public beta and Free include, are covered by the
 * beta quick start in Getting Started (17tnw2bme8j), using the same numbers as `betaOffer`.
 */
import {
  articlePath,
  articlesIn,
  articleNeighbours,
  findArticle,
  findCategory,
  relatedIn,
  type KnowledgeCollection,
} from './knowledge.ts'
import { betaOffer } from './betaOffer.ts'
import { searchArticles } from './search.ts'
import type { KnowledgeArticle, KnowledgeCategory } from './types.ts'


export const supportCategories: readonly KnowledgeCategory[] = [
  { id: 'getting-started', title: 'Getting Started', icon: '🚀', desc: 'Installing and activating, and an audience screen that is blank' },
  { id: 'display-outputs', title: 'Display & Outputs', icon: '🖥️', desc: 'Screens that are not listed, and NDI that will not switch on' },
  { id: 'scripture-bibles', title: 'Scripture & Bibles', icon: '📖', desc: 'Verses that will not open, and which translations you can use' },
  { id: 'timers-clocks', title: 'Timers & Clocks', icon: '⏱️', desc: 'Where the countdown appears' },
  { id: 'mobile-control', title: 'Mobile Control', icon: '📱', desc: 'Pairing, roles and removing a phone' },
  { id: 'troubleshooting', title: 'Troubleshooting', icon: '🔧', desc: 'Restarts, restored sessions and transcription' },
]

export const supportArticles: readonly KnowledgeArticle[] = [
  // ------------------------------------------------------------------ getting started
  {
    category: 'getting-started',
    slug: 'beta-quick-start',
    keywords: ['beta', 'start', 'activate', 'activation', 'account', 'sign in', 'pair', 'phone', 'help', 'report', 'broken'],
    startHere: true,
    title: 'Get started with the SelahCue beta',
    summary: 'Install SelahCue, activate it, pair a phone, and what to do when something goes wrong.',
    body: [
      {
        type: 'p',
        text: `The SelahCue public beta is free until the end of ${betaOffer.endsOn}. These are the four things to do first.`,
      },
      { type: 'h2', text: '1. Install SelahCue' },
      {
        type: 'p',
        text: 'Download the installer from the [Download](/download) page. The beta installers are not code-signed, so Windows and macOS warn you the first time. [Install SelahCue during the beta](/support/getting-started/install-selahcue) shows how to check the file and get past the warning on each system.',
      },
      { type: 'h2', text: '2. Activate it' },
      {
        type: 'p',
        text: 'You can present without activating. Activating connects the computer to your church’s SelahCue account, which is what unlocks the beta and the cloud features.',
      },
      {
        type: 'ol',
        items: [
          'Create your church’s account on the [sign-up page](/signup), then open the verification link we email you. The link expires after 24 hours.',
          'Open SelahCue. The **Activate SelahCue** card appears the first time; later you can find it under **Settings**, **Account**.',
          'Choose **Sign in to your SelahCue account**, enter your email and password, and press **Continue**. If your administrator gave you an enrollment key, choose **Enter an organisation enrollment key** instead.',
          'The computer needs an internet connection while it activates. You can keep presenting while it runs, and SelahCue keeps working offline afterwards.',
        ],
      },
      {
        type: 'callout',
        variant: 'info',
        title: 'During and after the beta',
        text: `During the beta your church can activate up to ${betaOffer.devices} computers, with no watermark, and has ${betaOffer.cloudTranscriptionHours} hours of cloud transcription and ${betaOffer.sermonNotes} sermon notes each week whenever cloud features are switched on. After ${betaOffer.endsOn} your church moves to the Free plan, which runs on one computer: the first one you activated. The other computers keep presenting offline, but they can no longer refresh their licence or use cloud features.`,
      },
      { type: 'h2', text: '3. Pair a phone' },
      {
        type: 'p',
        text: 'The SelahCue Controller phone app is not in the App Store or Google Play yet. When you have it:',
      },
      {
        type: 'ol',
        items: [
          'Put the phone on the same Wi-Fi network as the computer.',
          'On the computer, open **Settings**, **Network & Mobile**, and press **Manage devices**. The **Pair a device** panel shows a QR code.',
          'In the phone app, choose **Scan the pairing QR** and scan the code.',
          'On the computer, choose a role for the phone in the **Pending** request and press **Approve**. A code works once and lasts two minutes.',
        ],
      },
      {
        type: 'p',
        text: 'Full steps are in [Pair a phone](/docs/mobile-control/pair-a-phone). If it does not connect, see [My phone will not pair](/support/mobile-control/phone-wont-pair).',
      },
      { type: 'h2', text: '4. When something breaks' },
      {
        type: 'ol',
        items: [
          '**Keep the service going first.** If the audience screen is blank, work through [Nothing is showing on the audience screen](/support/getting-started/nothing-on-the-audience-screen). SelahCue saves as you work and restores your session after a restart: see [SelahCue restarted: what was restored?](/support/troubleshooting/after-a-restart-or-crash).',
          '**Look for your problem** in the [troubleshooting articles](/support#troubleshooting).',
          '**Tell us.** Email `support@selahcueapp.com` with your operating system, the SelahCue version from **Settings**, **About & Licensing**, what you were doing, and any message on screen, word for word. A screenshot helps. This build cannot export a diagnostics file yet, so those details are what we need.',
        ],
      },
      {
        type: 'callout',
        variant: 'warning',
        title: 'Keep church content out of your email',
        text: 'Do not send transcripts, sermon notes, song lyrics or other church content unless we ask for something specific.',
      },
      { type: 'h2', text: 'Not in the beta yet' },
      {
        type: 'ul',
        items: [
          '**Songs.** There is no song editor or hymn library yet. Make each song a presentation with one slide per verse or chorus, and add it to the plan as a Presentation item. A Song item cannot hold lyrics yet.',
          '**Lower thirds.** There are no lower-third items yet. Apply the built-in **lower-third** theme to an output to show text in a band at the bottom of the screen. It draws its own dark background, so it replaces that output’s background rather than sitting on top of it.',
          '**Repeated crashes.** SelahCue tells you to relaunch. It does not yet ask whether to resume or start clean.',
          '**Reconnected screens.** If a screen is unplugged and plugged back in, choose the display for that output again on the **Screens & Outputs** page.',
        ],
      },
      {
        type: 'p',
        text: 'These are coming in beta updates after launch.',
      },
      {
        type: 'p',
        text: 'The beta is pre-release software. Rehearse with it before a live service and keep a backup plan. The [Terms of Service](/terms) explain the beta in full.',
      },
    ],
  },
  {
    category: 'getting-started',
    slug: 'install-selahcue',
    keywords: ['install', 'download', 'installer', 'smartscreen', 'gatekeeper', 'unsigned', 'windows protected your pc', 'run anyway', 'open anyway', 'smart app control', 'checksum', 'sha-256', 'sha256', 'dmg', 'deb', 'ubuntu'],
    title: 'Install SelahCue during the beta',
    summary: 'Download the installer, check it, and get past the warnings Windows and macOS show for unsigned beta installers.',
    body: [
      {
        type: 'p',
        text: 'During the public beta, SelahCue’s installers are not code-signed. Windows and macOS warn you the first time you open them. That is expected during the beta. The steps below show how to check the file and continue.',
      },
      { type: 'h2', text: 'Download and check the file' },
      {
        type: 'ol',
        items: [
          'Download the installer for your computer from the [Download](/download) page. Only download SelahCue from that page.',
          'The Download page lists the **SHA-256** of each installer. Work out the SHA-256 of the file you downloaded and compare the two. On Windows, in PowerShell: `Get-FileHash <installer> -Algorithm SHA256`. On macOS, in Terminal: `shasum -a 256 <installer>`. On Ubuntu: `sha256sum <installer>`.',
          'If the two values are different, do not open the file. Delete it, download it again, and tell us if it still does not match.',
        ],
      },
      { type: 'h2', text: 'Windows' },
      {
        type: 'ol',
        items: [
          'Run the `-setup.exe` file you downloaded.',
          'Windows SmartScreen shows **Windows protected your PC**. Choose **More info**, then **Run anyway**.',
          'Finish the installer, then open **SelahCue Operator**. It starts the audience output window itself.',
        ],
      },
      {
        type: 'callout',
        variant: 'warning',
        title: 'If Windows blocks it with no Run anyway',
        text: 'On Windows 11, Smart App Control in enforcement mode can block unsigned apps outright, and some church IT policies do the same. The warning then has no option to continue. Ask whoever manages that computer, or install SelahCue on a different one.',
      },
      { type: 'h2', text: 'macOS' },
      {
        type: 'p',
        text: 'The macOS app is ad-hoc signed and is not notarised by Apple, so macOS blocks it the first time. On macOS 15 and later, Control-clicking the app and choosing **Open** no longer gets past this. Use **Open Anyway** instead.',
      },
      {
        type: 'ol',
        items: [
          'Open the `.dmg` file and drag **SelahCue Operator** to **Applications**.',
          'Open SelahCue Operator from Applications. macOS blocks it and shows a warning. Close the warning.',
          'Open **System Settings**, then **Privacy & Security**. Scroll down to the message about SelahCue Operator and click **Open Anyway**.',
          'Confirm that you want to open it, and enter an administrator name and password when macOS asks. SelahCue then opens.',
        ],
      },
      { type: 'h2', text: 'Ubuntu' },
      {
        type: 'p',
        text: 'The Ubuntu 24.04 installer is a `.deb` package. In a terminal, in the folder that holds it, run `sudo apt install ./<installer>`, using the file name you downloaded.',
      },
      { type: 'h2', text: 'Next' },
      {
        type: 'p',
        text: 'Activate SelahCue and pair a phone: see [Get started with the SelahCue beta](/support/getting-started/beta-quick-start).',
      },
    ],
  },
  {
    category: 'getting-started',
    slug: 'nothing-on-the-audience-screen',
    keywords: ['blank', 'black', 'blackout', 'go live', 'not showing', 'projector'],
    startHere: true,
    title: 'Nothing is showing on the audience screen',
    summary: 'Work through the usual reasons the audience screen is blank, starting with the most common.',
    body: [
      { type: 'p', text: 'Check these in order. Each one is something the console tells you about.' },
      {
        type: 'ol',
        items: [
          '**It is staged but not live.** Look at the two panels. If the item is in **Preview · Staged** and **Live · On air** says **Output idle**, press [[Enter]] or click **GO LIVE**. Staging alone never changes the audience screen.',
          '**Blackout is on.** The console says **Output is black: the audience sees nothing. Press B or click to restore.** Click **Restore output**, press [[B]] on the Live Console, or press [[Ctrl]]+[[Shift]]+[[B]] ([[⌘]]+[[Shift]]+[[B]] on a Mac) from any screen. Going live also releases a blackout.',
          '**The output was cleared.** **Clear Output** (the button, or [[Esc]] twice on the Live Console) empties the live output. Stage the item again and go live.',
          '**The output has no window or no monitor.** Open **Screens & Outputs**, check that the audience output’s toggle is on, and that its **Monitor** is set. See [Assign displays to outputs](/docs/display-outputs/assign-displays-to-outputs).',
          '**The display lost its signal.** A **SIGNAL LOST** banner appears and the output’s pill reads **NO SIGNAL**. Check the cable and the monitor, and see [What the on-screen status messages mean](/docs/troubleshooting/status-messages).',
          '**The single keys are not firing.** Space, Enter, B and the arrows only work on the Live Console, not on Settings or Screens & Outputs, and not while your cursor is in a text field. Click **GO LIVE** instead. The **Blackout** and **Clear Output** buttons, and the Ctrl or ⌘ + Shift chords, work from every screen.',
        ],
      },
      {
        type: 'p',
        text: 'The rule behind most of this is in [Preview, Live and Go Live](/docs/getting-started/preview-live-and-go-live).',
      },
    ],
  },

  // -------------------------------------------------------------- display & outputs
  {
    category: 'display-outputs',
    slug: 'no-display-to-choose',
    keywords: ['monitor', 'projector', 'second screen', 'assign', 'display'],
    title: 'An output has no monitor to choose',
    summary: 'The Monitor dropdown is missing, empty or says no displays found. Here is why, and what to try.',
    body: [
      {
        type: 'ul',
        items: [
          '**It only exists for two outputs.** Only **Audience — Main** and **Stage Display** have a Monitor choice. **Lower Third** and **Livestream Program** are virtual feeds with no window, so their row reads **No physical output**.',
          '**No displays found.** SelahCue builds its list of displays when it starts, so connect and power on your monitors and projectors first. If a display you connected afterwards is missing, restart SelahCue.',
          '**Check the list in Settings.** **Outputs & Displays** lists every display SelahCue knows about and which output it is assigned to.',
        ],
      },
      { type: 'h2', text: 'If two identical projectors swap' },
      {
        type: 'p',
        text: 'SelahCue tells displays apart by their position. If you swap the cables of two identical projectors, open **Screens & Outputs** and assign the displays again.',
      },
      {
        type: 'p',
        text: 'The full steps, including **Identify** to find out which screen is which, are in [Assign displays to outputs](/docs/display-outputs/assign-displays-to-outputs).',
      },
    ],
  },
  {
    category: 'display-outputs',
    slug: 'ndi-toggle-greyed-out',
    keywords: ['ndi', 'obs', 'vmix', 'stream', 'broadcast'],
    title: 'The NDI toggle is greyed out',
    summary: 'Why Broadcast as NDI cannot be switched on, and which builds can broadcast.',
    body: [
      {
        type: 'p',
        text: 'If **Broadcast as NDI** is disabled and the inspector shows **NDI runtime unavailable** with a warning triangle, your build was made without NDI support. The settings are still there, but nothing is transmitted.',
      },
      { type: 'h2', text: 'What to do' },
      {
        type: 'ul',
        items: [
          'Use a build that includes NDI. The Windows installer is built with it and carries the NDI runtime.',
          'Check you selected the right output. NDI is offered for **Audience — Main**, **Lower Third** and **Livestream Program**. The **Stage Display** has no NDI option.',
        ],
      },
      { type: 'h2', text: 'Other things that look like NDI problems' },
      {
        type: 'ul',
        items: [
          'If two outputs use the same **Source name**, the second is refused with a message that it is already broadcasting on another output. Give each a different name.',
          'Settings, under Outputs & Displays, lists **Network outputs** as **Coming soon**. The working control is the **NDI Output** section in the output’s inspector on Screens & Outputs.',
        ],
      },
      {
        type: 'p',
        text: 'The set-up steps are in [Send an output over NDI](/docs/display-outputs/ndi-output).',
      },
    ],
  },

  // ------------------------------------------------------------------ scripture
  {
    category: 'scripture-bibles',
    slug: 'verse-will-not-open',
    keywords: ['bible', 'scripture', 'reference', 'search', 'passage'],
    title: 'A verse will not open or stage',
    summary: 'The usual reasons a reference does nothing, and how to write it so it works.',
    body: [
      {
        type: 'ul',
        items: [
          '**Only a book name.** `Romans` on its own does not open anything. Add a chapter, such as `Romans 8`, or a verse, `Romans 8:28`.',
          '**A one-chapter book.** `Jude 9` is read as chapter 9. Write `Jude 1:9`.',
          '**A range across chapters.** Ranges must stay inside one chapter: `Rom 8:28-30` works, a range that crosses into the next chapter does not.',
          '**The verse is not in that translation.** SelahCue tells you the verse is not present in the translation you picked, and stages nothing. Try another translation from the picker.',
          '**Several references at once.** `John 3:16; 1 Cor 13:4` gives one result for each reference. Open them one at a time.',
          '**It is a keyword search.** Words that are not a reference are searched as keywords: every word must appear in the verse (as plain text, so a short word also matches longer ones), and results are listed in Bible order, not ranked.',
        ],
      },
      { type: 'h2', text: 'If the arrow keys move the plan instead' },
      {
        type: 'p',
        text: '[[↑]] and [[↓]] move through verses only once a chapter is open. [[Space]] and [[→]] always step the service plan, not verses. Open the chapter first with [[Enter]] on a search result.',
      },
      {
        type: 'p',
        text: 'More examples are in [Find and stage a verse](/docs/scripture-bibles/find-and-stage-a-verse).',
      },
    ],
  },
  {
    category: 'scripture-bibles',
    slug: 'niv-esv-nlt-not-available',
    keywords: ['licence', 'license', 'translation', 'bible', 'copyright'],
    title: 'Can I use NIV, ESV or NLT?',
    summary: 'Licensed translations are not available in this build. These are the translations you can use today.',
    body: [
      {
        type: 'p',
        text: 'Not yet. Licensed translations such as NIV, ESV and NLT are not available in this build, and nothing in the app downloads or unlocks them. The Scripture settings say it directly: importing a licensed module or connecting a licensed Bible service is **Not available in this build yet**.',
      },
      { type: 'h2', text: 'What you can use' },
      {
        type: 'p',
        text: 'Five translations are built in and work offline: KJV, WEB, ASV, WEBBE and DBY (Darby). The About page lists them as public domain. See [Included Bible translations](/docs/scripture-bibles/included-translations).',
      },
      { type: 'h2', text: 'Young’s Literal Translation' },
      {
        type: 'p',
        text: 'You may see YLT listed in Settings or About. It is not installed and cannot be downloaded in this build.',
      },
      {
        type: 'callout',
        variant: 'warning',
        title: 'If you add the text yourself',
        text: 'SelahCue does not supply a licence for any translation. If you type text from a translation that is not public domain onto a slide, make sure you have permission to use it.',
      },
    ],
  },

  // ---------------------------------------------------------------------- timers
  {
    category: 'timers-clocks',
    slug: 'timer-not-on-audience-screen',
    keywords: ['countdown', 'clock', 'time up', 'stage'],
    title: 'The timer does not show on the audience screen',
    summary: 'That is by design: the countdown is for the stage display. Here is how to see it.',
    body: [
      {
        type: 'p',
        text: 'The service timer appears on the **stage display** and in the chip at the top of the console. The audience screen never shows it. Settings, under Outputs & Displays, shows this as a locked rule for TIME UP: **Locked · stage only**.',
      },
      { type: 'h2', text: 'To see the countdown' },
      {
        type: 'ol',
        items: [
          'Assign a monitor to the **Stage Display** output ([Assign displays to outputs](/docs/display-outputs/assign-displays-to-outputs)).',
          'Start a timer in the **Service Timer** tab ([Run the service timer](/docs/timers-plans/service-timer)).',
          'For a big countdown, choose the **Timer-only** stage theme.',
        ],
      },
      {
        type: 'callout',
        variant: 'info',
        title: 'No stage screen?',
        text: 'The chip at the top of the console always mirrors the readout, so you can follow the countdown there even without a stage display.',
      },
    ],
  },

  // ------------------------------------------------------------------ mobile
  {
    category: 'mobile-control',
    slug: 'phone-wont-pair',
    keywords: ['pairing', 'pair', 'qr', 'wifi', 'wi-fi', 'connect', 'controller', 'tablet'],
    startHere: true,
    title: 'My phone will not pair',
    summary: 'A checklist for when the controller app cannot connect to the desktop.',
    body: [
      { type: 'p', text: 'Work down this list. Most failures are one of the first four.' },
      {
        type: 'ol',
        items: [
          '**Same network.** The phone must be on the same Wi-Fi as the desktop.',
          '**Keep the Remote Control page open.** The desktop only looks for new pairing requests while that page is open. Find it under Settings, Network & Mobile, **Manage devices**.',
          '**Use a fresh code.** A code lasts two minutes and works once. It is used up the moment a phone connects, even if the request is then denied or times out. Press **New code**; the code is not renewed on its own.',
          '**Approve on the desktop.** The phone shows **Waiting for the host to allow this device**. Choose a role and press **Approve** in the Pending request on the desktop. If nobody does within about two minutes the request expires.',
          '**Scan instead of discover.** If the phone does not list your desktop, your network may be blocking automatic discovery. Scanning the QR code does not rely on it.',
        ],
      },
      { type: 'h2', text: 'What the errors mean' },
      {
        type: 'ul',
        items: [
          '**pairing rejected: forbidden**: the desktop denied the request, did not approve it in time, or is not accepting pairing. Make a new code and try again.',
          '**pairing rejected: unauthenticated**: the code was wrong, expired or already used. The same message appears when the desktop already has too many pending requests, so approve or deny the ones waiting on the Remote Control page.',
          '**That is not a valid SelahCue pairing invite**: what the app scanned or you typed is not a SelahCue invite.',
        ],
      },
      {
        type: 'callout',
        variant: 'info',
        title: 'Still failing?',
        text: 'Pairing uses your local network rather than the internet. We have not yet tested pairing on networks that stop devices from talking to each other, which some guest networks do. If everything above checks out, try the desktop and phone on a different network.',
      },
      {
        type: 'p',
        text: 'Full steps: [Pair a phone](/docs/mobile-control/pair-a-phone).',
      },
    ],
  },
  {
    category: 'mobile-control',
    slug: 'phone-cannot-go-live',
    keywords: ['role', 'producer', 'assistant', 'viewer', 'permission'],
    title: 'My phone cannot go live, clear or run the timer',
    summary: 'What a paired phone is allowed to do depends on its role. Here is how to check and change it.',
    body: [
      {
        type: 'p',
        text: 'Only the **Producer** role can go live, clear, blackout and run the timer from a phone. An **Assistant** can step through the plan and stage items, but only to Preview. A **Viewer** can only watch.',
      },
      { type: 'h2', text: 'Change the role' },
      {
        type: 'ol',
        items: [
          'On the desktop, open Settings, Network & Mobile, **Manage devices**.',
          'In the **Paired devices** table, change the device’s role from its dropdown.',
          'If the phone’s buttons have not changed, disconnect and reconnect the app so it picks up the new role.',
        ],
      },
      {
        type: 'callout',
        variant: 'info',
        title: 'Why the buttons can look wrong',
        text: 'The desktop applies a role change straight away, but the phone’s buttons update when it reconnects. In between, an Assistant’s Scripture tab can still say double-tap to send live, and the desktop will refuse the go-live as not allowed.',
      },
      {
        type: 'p',
        text: 'No role lets a phone edit the plan, send stage messages or manage devices. See [What each phone role can do](/docs/mobile-control/phone-roles).',
      },
    ],
  },
  {
    category: 'mobile-control',
    slug: 'remove-a-paired-phone',
    keywords: ['revoke', 'unpair', 'device', 'security'],
    title: 'Remove a paired phone',
    summary: 'Revoke a device from the desktop so it can no longer control SelahCue, and what happens on the phone.',
    body: [
      {
        type: 'ol',
        items: [
          'On the desktop, open Settings, Network & Mobile, **Manage devices**.',
          'Find the device in **Paired devices** and press **Revoke**. The button turns into **Confirm?** for a few seconds; press it again to confirm.',
        ],
      },
      {
        type: 'p',
        text: 'Revoking takes effect on that device’s next request. The phone then shows **Access removed** and a **Scan QR to pair again** button, so it can be paired again with a new code.',
      },
      {
        type: 'callout',
        variant: 'warning',
        title: 'Disconnecting on the phone is not the same',
        text: 'The phone’s **Disconnect this device** only clears the details stored on the phone. It does not tell the desktop, so the device stays in the list, and stays trusted, until you revoke it from the desktop.',
      },
      {
        type: 'p',
        text: '**Revoke all** and **Regenerate** appear in Settings but are disabled in this build. Revoke devices one at a time.',
      },
    ],
  },

  // -------------------------------------------------------------- troubleshooting
  {
    category: 'troubleshooting',
    slug: 'after-a-restart-or-crash',
    keywords: ['crash', 'recovery', 'autosave', 'restore', 'restart', 'session'],
    title: 'SelahCue restarted: what was restored?',
    summary: 'What you should see after a crash or restart, and what to do if the plan will not open.',
    body: [
      {
        type: 'p',
        text: 'SelahCue saves as you work and restores your session automatically when it relaunches. You should see a dismissible **Session restored** notice, with your plan, what was live and staged, blackout, and any running countdown back as they were at the last save (up to five seconds earlier for a countdown).',
      },
      { type: 'h2', text: 'If it says it started clean' },
      {
        type: 'p',
        text: 'If SelahCue was launched three times in 60 seconds without staying up, it starts with a clean session instead. The notice says **Started clean after repeated restarts**. Your previous session is kept, not deleted. Relaunch once the app is stable, and it resumes that session.',
      },
      { type: 'h2', text: 'If the plan will not open' },
      {
        type: 'p',
        text: 'The Service Plan screen may say **Couldn’t open the plan** and offer **Restore last autosave** when a recent autosave exists. Press it, then check the plan: the reply is **Restore requested**, not a confirmation that the restore worked. SelahCue refuses the restore if the plan has changed since the autosave was captured.',
      },
      {
        type: 'callout',
        variant: 'warning',
        title: 'There is no manual choice yet',
        text: 'This build does not ask whether to resume or start clean. The behaviour above is automatic. Back up, restore and diagnostics export are shown but disabled in Settings.',
      },
      {
        type: 'p',
        text: 'More on what is saved and where: [Working offline and how autosave works](/docs/getting-started/offline-and-autosave).',
      },
    ],
  },
  {
    category: 'troubleshooting',
    slug: 'transcription-will-not-start',
    keywords: ['speech', 'whisper', 'microphone', 'mic', 'model', 'download', 'transcript'],
    title: 'Transcription will not start',
    summary: 'First-time setup for on-device transcription, microphone errors, and what to check when cloud assistance is unavailable.',
    body: [
      { type: 'h2', text: 'The first time: a model download' },
      {
        type: 'p',
        text: 'In local mode, the speech model runs on your computer. The first time you press **Start listening** in local mode, connect to the internet to download the model. Local transcription can run offline once the download finishes. If the download stops or you cancel it, start it again from the beginning.',
      },
      {
        type: 'p',
        text: 'The download size depends on the model in your build. Allow time and disk space for the download before the service.',
      },
      { type: 'h2', text: 'Messages and what they mean' },
      {
        type: 'ul',
        items: [
          '**You’re offline… Connect to the internet once.** The model has not been downloaded yet and there is no connection.',
          '**Download couldn’t be verified.** The file did not match its expected checksum. Download it again.',
          '**Download interrupted.** The connection dropped. Start the download again.',
          '**This build does not include on-device speech-to-text.** You are running a build made without it.',
          '**On-device STT model not downloaded: transcription unavailable.** Shown by Pre-service Check until the model is downloaded.',
        ],
      },
      { type: 'h2', text: 'No audio reaching the microphone' },
      {
        type: 'p',
        text: 'If the console says **No audio is reaching the microphone**, on macOS, grant microphone access in System Settings under Privacy & Security, Microphone, then stop and start listening again.',
      },
      {
        type: 'callout',
        variant: 'info',
        title: 'Where the audio goes',
        text: 'If cloud transcription is available and you opt in, the desktop app streams audio directly to Deepgram over the internet. When you request a sermon note, the app sends the transcript text to SelahCue for processing. That request needs separate consent and an internet connection.',
      },
      {
        type: 'p',
        text: 'For cloud assistance, check that you’re signed in, your desktop is activated, your consent for that feature is current, and your church has weekly allowance left. Cloud access may still be getting set up for your account, or the service may be temporarily unavailable. For transcription, you can switch to local mode if you have its model downloaded.',
      },
      {
        type: 'p',
        text: 'If a sermon note request fails, keep the source transcript and any prior draft. Retry when the connection and cloud service are working again and you have consent and allowance for a new request.',
      },
    ],
  },
]

export const support: KnowledgeCollection = {
  root: '/support',
  categories: supportCategories,
  articles: supportArticles,
}

export const supportPath = (a: KnowledgeArticle): string => articlePath(support.root, a)
export const findSupportArticle = (category: unknown, slug: unknown) => findArticle(support, category, slug)
export const findSupportCategory = (id: unknown) => findCategory(support, id)
export const searchSupport = (query: string) => searchArticles(support.articles, support.categories, query)
export const supportIn = (categoryId: string) => articlesIn(support, categoryId)
export const supportNeighbours = (a: KnowledgeArticle) => articleNeighbours(support, a)
export const supportRelated = (a: KnowledgeArticle) => relatedIn(support, a)
