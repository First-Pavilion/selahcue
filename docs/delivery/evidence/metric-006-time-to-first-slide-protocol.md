# METRIC-006 usability test protocol: new-operator time to first slide

ClickUp [17tnw2bmxd8](https://app.clickup.com/t/17tnw2bmxd8) (Public Beta W8; go/no-go 12 Dec 2026).

**What is measured.** PRD §31 (Success metrics) defines METRIC-006 as "New-operator
time-to-first-slide: ≤10 minutes (usability test)". PRD §32 makes it a launch criterion. This
protocol fixes how the test is run, so that the result is repeatable and can be compared between
releases. The UX flows it tests are still "un-validated design intent" (`docs/design/UX-FLOWS.md`),
so the problems it finds are as useful as the time it measures.

## 1. Participants

- **Count:** at least 3, ideally 5. Run each participant alone.
- **Must:**
  - never have used SelahCue: no prior session, demo or video walkthrough;
  - be the kind of person who runs slides at church: a volunteer or staff member who has operated
    presentation software (ProPresenter, EasyWorship, PowerPoint, OpenLP, Google Slides) at least
    once in the last year;
  - be comfortable with a laptop on the platform under test.
- **Must not:** have worked on SelahCue, have seen its Figma designs, or have watched an earlier
  participant.
- **Mix (aim for):** at least one participant with no dedicated church-presentation software
  experience, and at least one on each of Windows and macOS if both platforms are tested. Record
  any accessibility needs, and include a keyboard-only or screen-reader user where possible
  (ARCH-UX-REVIEW m10).
- **Consent:** written consent to observation and screen recording. Results are recorded under a
  participant code (P1, P2, …), never a name.

## 2. Setup state

Reset the machine to this exact state before **every** participant:

1. The app is freshly installed from the public beta package (as in the installed-app checklists,
   sections A), on the same machine model for every participant.
2. **Never launched, from a clean VM (or disk) snapshot: mandatory.** Uninstalling is not enough:
   the shared data directory and the "SelahCue" credentials survive an uninstall (checklists,
   sections J). Take the snapshot after step 1 and restore it before every participant. The
   first-run **Activate SelahCue** dialog must appear on launch.
   - Participants will see the seeded demo plan **Sunday Service** that a clean start creates
     (`selahcue-desktop/src/main.rs`). That is part of the real first-run experience: leave it, and
     record whether participants try to use it.
3. **No account.** The participant is not given an account, email or enrollment key. Account setup
   is optional ("Live presentation works without activation"), and the participant decides what to
   do with the dialog.
4. Two displays: the laptop screen for the operator, and a second display or projector as the
   audience (main) screen, extended (not mirrored). Nothing else is plugged in.
5. Network connected (normal church conditions), with no phone paired.
6. The app icon is visible: on the Windows taskbar or desktop, or in the macOS Dock. The app is
   **not running**.
7. Screen recording running on the operator display (with the system clock visible), plus a phone
   or camera recording the audience display, so the stop event can be timed from video.
8. On the desk: a printed task card (section 3). No other notes or documentation.

## 3. Task (read exactly; also on the printed card)

> "Imagine you are the volunteer running the screens at church this Sunday. This is a program
> called SelahCue that is already installed on this computer. The big screen over there is what
> the congregation sees.
>
> Your task: make the big screen show a slide that says **Welcome to Grace Church**.
>
> Work the way you normally would, and please think aloud as you go. You can use anything on the
> computer. I can't help you with the task itself, but tell me if you want to stop. When you think
> you are done, say 'done'. Start whenever you are ready."

Then say nothing more about the task. The wording is deliberately neutral. It does not say "Service
Plan", "Presentation", "slide editor", "GO LIVE" or "account", so it does not point to any one
route. Any route that puts a slide with that text on the main output counts.

## 4. What the observer may and may not say

**May say:**

- The task card wording again, word for word, if asked.
- "Please keep thinking aloud." (after about 20 seconds of silence)
- "What are you looking for?" or "What do you expect to happen?" (neutral prompts, at most once a
  minute)
- "I can't answer that during the task. What would you do if I weren't here?"
- "You can stop whenever you like."
- Fixes for a problem outside the app: a cable falls out, the laptop sleeps, or the OS shows a
  dialog unrelated to SelahCue. Stop the clock while you fix it and record it.

**May not say or do:**

- Name or point to any control, menu, surface, shortcut or route.
- Confirm or deny whether they are on the right track ("yes", "nearly", "not there").
- Answer questions about the app, or explain an error message.
- Touch the keyboard or mouse.
- React (nodding, sighing) to what they do.

**Assists.** If the participant is stuck for **3 minutes** with no progress, or asks to give up,
the observer may give **one** scripted assist, and it is recorded:

> "There is a way to make a new slide in SelahCue. Have a look around the app's menu."

A participant who needs an assist is recorded as **completed with assist**, which does not count as
an unassisted completion (section 7). If they are still stuck 3 minutes after the assist, or at
**20 minutes** in total, end the task and record **not completed**.

## 5. Start and stop events

- **Start (t = 0):** the moment the participant first opens the app: the click on the app icon or
  Start-menu entry that launches SelahCue. Time it from the screen recording.
- **Stop:** the first video frame where a slide containing the text "Welcome to Grace Church" is
  visible on the **main (audience) output**. Small typos count ("Welcome to Grace Chruch"), as long
  as it is clearly the requested slide. Not a stop: text only in the operator's **PREVIEW · STAGED**
  panel, text on the **stage** display only, or the slide shown in an editor.
- **Excluded time:** pauses for problems outside the app (section 4) are subtracted, and recorded.
- **Time to first slide** = stop − start − excluded time, in mm:ss, read from the video.

## 6. What to record

For each participant, record:

- **Times:** start, stop, excluded time, time to first slide; also the time at each milestone
  (first-run dialog dismissed or account step left; first slide created; slide staged or live).
- **What happened to the first-run dialog:** Skip, sign-in attempt, create-account attempt (in the
  browser), enrollment-key attempt, closed with ✕, or Esc; and the time spent on it.
- **Route taken:** for example Presentation › ＋ New Presentation › Edit ▸ › + Add slide › T Text ›
  ▶ Present, or Service Plan › ＋ Presentation › link, or a scripture or another route. Note every
  surface visited, in order.
- **Errors and wrong turns:** each one, with the time and what the participant said.
- **Assist:** yes or no, and when.
- **Quotes:** verbatim think-aloud lines that explain confusion or delight.
- **After the task:** SEQ (Single Ease Question, 1–7: "Overall, how difficult or easy was the task
  to complete?"), and "What, if anything, would have made this quicker?"
- **Environment:** OS and version, build version, machine, displays.

### Results table

| Participant | Platform / build | Prior software | First-run dialog: action, time | Route | Time to first slide (mm:ss) | Excluded (mm:ss) | Assist (Y/N, at) | Completed (Unassisted / Assisted / No) | SEQ (1–7) | Key problems (issue links) |
|---|---|---|---|---|---|---|---|---|---|---|
| P1 | | | | | | | | | | |
| P2 | | | | | | | | | | |
| P3 | | | | | | | | | | |
| P4 | | | | | | | | | | |
| P5 | | | | | | | | | | |
| **Summary** | | | | | Median: | | Assists: | Unassisted ≤10:00: _ of _ | Median: | |

## 7. Pass rule

The PRD gives only the target (≤10 minutes). **Proposed rule, owner to ratify** before the first
session:

> METRIC-006 **passes** when every participant reaches the first slide **unassisted within
> 10:00**, or, with 5 or more participants, all but one do.

With 3 participants this means 3 of 3; with 5, at least 4 of 5. Otherwise METRIC-006 **fails**.
Report the median time to first slide alongside the verdict, as context (it is not a separate
condition: the rule above already implies it is within 10:00). Report the result exactly as measured. Do not re-run a
participant, and do not drop an outlier.

If the participants included both Windows and macOS, apply the rule to the combined group, and
also report each platform's median.

## 8. Reporting problems found

1. Within 24 hours, write up each distinct problem once, with: what happened, how many
   participants hit it, the time it cost, a quote, and the screen-recording timestamp.
2. **Severity:**
   - **Blocker:** it stopped completion or forced an assist.
   - **Major:** it cost more than 1 minute, or two or more participants hit it.
   - **Minor:** anything else.
3. Raise a ClickUp task in the SelahCue delivery list for each Blocker and Major. Link it to this
   ticket (17tnw2bmxd8) and to METRIC-006, and paste the link into the results table. Group Minors
   into one task.
4. Add a short results section to the bottom of this file (or a dated sibling file in
   `docs/delivery/evidence/`) with the filled table, the pass/fail verdict, and the issue links.
   Post the verdict as a comment on 17tnw2bmxd8.
5. Keep recordings private: they show people's faces and voices. Store them in the owner's
   restricted storage, not in git, and delete them after the go/no-go unless the participant
   agreed to longer.

## 9. Observer checklist (per participant)

- [ ] Machine reset to the section 2 state; first-run dialog appears on a test launch, then is reset again.
- [ ] Both recordings running; clock visible.
- [ ] Consent signed; participant code assigned.
- [ ] Task read word for word from section 3.
- [ ] Assists and excluded time logged as they happen.
- [ ] SEQ and the debrief question asked.
- [ ] Row added to the results table; problems logged.
