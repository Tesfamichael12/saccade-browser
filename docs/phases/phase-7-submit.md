# Phase 7: Report and Submit

**Goal:** explain the finished project honestly and submit everything the brief asks for.

**Depends on:** Phase 6. Collecting evidence, correcting the document and community work should
start during Phase 0.

## Feature list

| ID | Output | What it contains | Level |
|---|---|---|---|
| F7.1 | Corrected project document | Accurate comparison, promises and technical details | Must |
| F7.2 | Claims record | Every public claim with its evidence | Must |
| F7.3 | Final report | Goals, process, results, problems and impact | Must |
| F7.4 | Research answers | An answer to each [research question](../research.md) | Must |
| F7.5 | Rust and Blood case study | What the comparison taught us | Must |
| F7.6 | Presentation and live demo | A clear story with an offline backup | Must |
| F7.7 | Brand pack | Logo, banner, charts and templates | Must |
| F7.8 | Community record | Posts, testers, feedback and resulting changes | Must |
| F7.9 | Starter tasks | At least five tasks for new contributors | Must |
| F7.10 | Complete submission | Checked files, links and email | Must |
| F7.11 | Technical article | A detailed explanation of one difficult problem | Should |
| F7.12 | Amharic introduction | A short guide and announcement in Amharic | Should |

## Work

### 7.1 Correct the project document

The original document compares Saccade unfairly with other tools and promises some things we cannot
deliver. Make these changes in its editable source.

**Comparison table**

| Current text | Correct it to |
|---|---|
| Playwright MCP: "Full view or none" | It also lists changes when an action changes the page a little |
| Playwright MCP: several actions "Not listed" | It can fill many fields in one call (`browser_fill_form`) and run a code snippet (`browser_run_code_unsafe`) |
| Playwright MCP: "Offers page search" | Also depth limits, reading one part of the page and saving a view to a file |
| agent-browser: short description | Add change reports with `--observe`, view filters, batches, allowed sites and action policies |
| Stagehand: only in the appendix | Add it to the table after checking its documentation |
| "Not listed" | Say "not found in the documentation we read", with the date of the check |

After the table, separate what every modern tool has from the four things we focus on.

**Promises and technical details**

| Topic | Change |
|---|---|
| Token goal | Replace "at least 40%" with the target set from the Phase 2 baseline, at a similar success rate |
| Token counts | Say "estimated tokens in Saccade's output" and name the counter |
| Budget | Say "no silent loss". Never say that every button always fits |
| Element IDs | Valid only inside one loaded document |
| Page "quiet" | Use the exact settle rule from Phase 2 |
| Data blocked | Exact request count; size is only an estimate |
| Untrusted text | "Reduces" the risk of hidden instructions, not "prevents" |
| Network port | Match the connection method we really use |
| Saved logins | Describe what happens without a system keychain, or remove the feature |
| Replay | Explained replay, not perfect replay |
| Languages | Describe the Rust and Blood comparison and its result |
| Amharic | Use our own page results, separate from the sentence results in the paper |
| Features | Update the count after postponed items are removed |
| Missing details | Group name, department, repository link and member table |
| Copyright year | Match `LICENSE.md` |

Check each research claim against the paper itself. For example, one cited study found views about
56% smaller with no statistically significant loss of success. That is weaker than "no loss".

### 7.2 Community work

- Publish the introduction, demo, call for testers, technical article, results and release posts.
- Prepare at least five small starter tasks with clear steps and a way to check the result.
- Invite people directly as well as posting. The goals are 10 outside testers, 3 outside issues and
  1 merged outside contribution.
- Read each community's rules first and say that we are the authors.
- Reply to each message within 24 hours.
- Never buy stars, write false comments or ask for votes.
- Record useful feedback, what we changed and the link. Ask before using someone's name.

### 7.3 Brand

Prepare the logo, repository banner, square post image, benchmark chart, 30-second terminal demo and
slide template in `brand/`. Every chart must show its units, the tools' versions and where the raw
results are.

### 7.4 Final report

| Section | Evidence |
|---|---|
| Goals and results | Each objective with its target, result and proof |
| Development process | Phases, decision notes and pull requests |
| Rust and Blood comparison | Rules, results, decision and what we learned |
| Problems and solutions | At least five real problems from the project log |
| Community | Posts, replies, testers and contributions |
| Impact and feedback | Feedback record and the changes it caused |
| Limits and future work | Known problems and postponed features |

Report missed goals directly: what we aimed for, what happened and why. Good examples for the
problems section already exist: the paging bug, the Amharic count, the password leak and the
slowdown on large pages.

### 7.5 Presentation

A 12-minute plan, to adjust if a limit is announced:

| Time | Content |
|---|---|
| 1 min | The problem: one real page as an agent sees it |
| 1 min | The idea behind Saccade |
| 4 min | Demo: shop task, a caught failure, the receipt, then replay with Wi-Fi off |
| 2 min | How it works |
| 2 min | Benchmark results, and Rust compared with Blood |
| 1 min | Community and feedback |
| 1 min | What we learned and what comes next |

Practise at least twice, including once without internet. Keep a recorded demo on two devices.
Every member should be able to explain the whole project and their own part.

### 7.6 Submit

- [ ] The repository opens in a private browser window.
- [ ] README, LICENSE, CONTRIBUTING and CODE_OF_CONDUCT are complete.
- [ ] The public version installs by following the README.
- [ ] All automated checks pass.
- [ ] The report contains real results and screenshots.
- [ ] Logo and graphics are in `brand/`.
- [ ] Names, ID numbers and roles have been checked by each member. Keep ID numbers out of the
      public repository.
- [ ] A second person has checked the email address, attachments and links.
- [ ] The email has been sent, and the sent copy and attachments have been opened and checked.

## The report in depth

### Claims record

Create one row for every number or strong statement in the README, report, slides and posts:

| Claim | Evidence | Conditions | Checked by |
|---|---|---|---|
| "Stops 20 of 20 planted failures" | Link to the test run | Local pages, version and browser | Name |
| "Uses X% less data in lite mode" | Link to raw results | Which pages and which comparison | Name |

If a row has no evidence, remove the claim. This is the easiest way to avoid repeating the mistakes
found in the first project document.

### How to present a result

For each result, answer five questions:

1. What did we want to know?
2. What did we do?
3. What happened, including the range between runs?
4. What could be wrong with this result?
5. What does it mean for someone using Saccade?

### How to describe a problem

| Part | Example: paging bug |
|---|---|
| What we saw | The next page was empty and had the same cursor |
| Why it mattered | An agent could repeat the request forever |
| Cause | One item was larger than the complete budget |
| What we changed | Shorten the item, keep its ID and always move forward |
| How we know it works | A test follows cursors through 400 random pages |
| What we learned | Test guarantees with unusual input, not only examples |

Use this structure for at least five problems.

### Questions to prepare for

| Likely question | Where the answer comes from |
|---|---|
| Why not use Playwright MCP? | Phase 4 comparison |
| How do you know an agent still succeeds with less text? | Budget curve |
| What happens if the page lies to the agent? | Threat model |
| Why did you use two languages? | Phase 6 decision |
| Does it work in Amharic? | English/Amharic results |
| What is the biggest weakness? | Known limits |
| Which part was the most difficult? | Project log |

### Individual contributions

Each member writes a short section: what they built, one problem they solved, one review they gave
and what they learned. Link to real pull requests. Check that the combined report describes
everyone's work fairly.

## Order of work

| Step | Task | Depends on |
|---|---|---|
| 1 | Start the claims record and project log | Phase 0 |
| 2 | Correct the original document and comparison table | Phase 0 |
| 3 | Create the logo and starter tasks | – |
| 4 | Publish progress and collect feedback | 3 |
| 5 | Draft the report while phases finish | 1 |
| 6 | Add final results and answer the research questions | Phase 6 |
| 7 | Check every claim against its evidence | 6 |
| 8 | Prepare and practise the presentation | 6 |
| 9 | Complete the submission checks and send | 7, 8 |

## Done when

- [ ] The corrected project document matches the released product.
- [ ] Every number in the report and slides links to evidence.
- [ ] Each objective has a clear result, including any we missed.
- [ ] The demo works offline and has a backup.
- [ ] The complete submission has been sent and checked.

## Risks

| Risk | Response |
|---|---|
| Evidence is missing at the end | Save screenshots, links and results during every phase |
| Few people respond to posts | Contact testers directly and offer very small tasks |
| The live demo fails | Switch to the recorded demo and continue |
| The report and product disagree | One person checks each claim against the released version |
