/**
 * GENERATED FILE. DO NOT EDIT BY HAND.
 * Source of truth: docs/legal/TERMS-OF-SERVICE-PLATFORM-DRAFT.md
 * Regenerate:      npm run sync:legal (in implementation/marketing)
 *
 * `tests/legal.test.ts` regenerates this in memory and fails if it differs from the
 * committed text, so the page can never drift from the markdown drafts.
 */
import type { LegalDocument } from './types.ts'

export const termsOfService: LegalDocument = {
  "source": "docs/legal/TERMS-OF-SERVICE-PLATFORM-DRAFT.md",
  "title": "SelahCue Terms of Service",
  "banner": {
    "headline": [
      {
        "kind": "strong",
        "children": [
          { "kind": "text", "text": "DRAFT — NOT LEGAL ADVICE — REQUIRES REVIEW BY A QUALIFIED LAWYER BEFORE PUBLICATION" }
        ]
      }
    ],
    "notes": [
      {
        "kind": "paragraph",
        "inline": [
          { "kind": "text", "text": "Version 0.5 (draft, 2026-11-30). Status: Draft — pending owner sign-off. Every " },
          { "kind": "placeholder", "name": "PLACEHOLDER" },
          { "kind": "text", "text": " must be filled and every launch-readiness condition in " },
          { "kind": "code", "text": "docs/legal/LEGAL-DRAFT-NOTES.md" },
          { "kind": "text", "text": " §4 must be satisfied before publication. This draft describes the Free desktop release and the public beta that runs on top of it. Clauses the owner and counsel must accept as new risk allocations are listed in the notes file §6." }
        ]
      }
    ]
  },
  "version": { "number": "0.5", "status": "draft", "date": "2026-11-30", "line": "Version 0.5 (draft, 2026-11-30)", "source": "banner" },
  "facts": [
    {
      "inline": [
        { "kind": "strong", "children": [{ "kind": "text", "text": "Provider:" }] },
        { "kind": "text", "text": " First Pavilion Technologies, trading as SelahCue" }
      ],
      "children": []
    },
    {
      "inline": [
        { "kind": "strong", "children": [{ "kind": "text", "text": "Registered address:" }] },
        { "kind": "text", "text": " 4, Law Castle, Taiwo Street, Omida, Abeokuta, Ogun State, Nigeria" }
      ],
      "children": []
    },
    {
      "inline": [
        { "kind": "strong", "children": [{ "kind": "text", "text": "Registration number:" }] },
        { "kind": "text", "text": " 1557879" }
      ],
      "children": []
    },
    {
      "inline": [
        { "kind": "strong", "children": [{ "kind": "text", "text": "Contact:" }] },
        { "kind": "text", "text": " " },
        { "kind": "code", "text": "support@selahcueapp.com" },
        { "kind": "text", "text": " · " },
        { "kind": "strong", "children": [{ "kind": "text", "text": "Legal notices:" }] },
        { "kind": "text", "text": " " },
        { "kind": "code", "text": "support@selahcueapp.com" }
      ],
      "children": []
    },
    {
      "inline": [
        { "kind": "strong", "children": [{ "kind": "text", "text": "Effective date:" }] },
        { "kind": "text", "text": " " },
        { "kind": "placeholder", "name": "EFFECTIVE_DATE" }
      ],
      "children": []
    }
  ],
  "summary": {
    "id": "summary",
    "number": null,
    "title": "Summary in plain language",
    "level": 2,
    "blocks": [
      {
        "kind": "paragraph",
        "inline": [
          { "kind": "text", "text": "This summary helps you understand the Terms. If it conflicts with the full Terms below, the full Terms apply." }
        ]
      },
      {
        "kind": "list",
        "items": [
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "Who agrees." }] },
              { "kind": "text", "text": " These Terms are an agreement between SelahCue and the church or organisation that uses SelahCue. The person who accepts them confirms they are allowed to accept on the organisation's behalf." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "What you get." }] },
              { "kind": "text", "text": " A licence to install and use the SelahCue desktop app on computers your organisation controls. Core presentation features work offline. When installers are published, you can get them without an account. Activate a device to use account-linked features." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "Ongoing Free access." }] },
              { "kind": "text", "text": " Free runs on one computer and includes 20 cloud transcription minutes and one sermon note per church per week. This release has no paid checkout." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "The public beta." }] },
              { "kind": "text", "text": " Until the end of 5 May 2027, churches that sign up for themselves also get the Beta plan at no charge: up to 10 computers, no watermark, and 3 hours of cloud transcription and 5 sermon notes per church each week. Cloud features may be switched off at times, including at launch. Beta software can have bugs and is provided without warranty." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "After the beta." }] },
              { "kind": "text", "text": " Your church carries on with Free. Only the first computer you activated stays connected. Your other computers keep presenting offline, but they stop refreshing their licence and cannot use cloud features." }
            ],
            "children": []
          },
          {
            "inline": [
              {
                "kind": "strong",
                "children": [{ "kind": "text", "text": "Your content is yours." }]
              },
              { "kind": "text", "text": " Slides, songs, media, transcripts and notes belong to you or the people you licensed them from. You are responsible for having the rights to show them and for telling people when services are transcribed." }
            ],
            "children": []
          },
          {
            "inline": [
              {
                "kind": "strong",
                "children": [{ "kind": "text", "text": "Optional cloud features." }]
              },
              { "kind": "text", "text": " After administrator opt-in, cloud transcription streams audio directly to Deepgram. When you request a sermon note, SelahCue uses the selected transcript text to process the request with OpenAI. Processing can take place abroad." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "AI can be wrong." }] },
              { "kind": "text", "text": " Transcripts can contain mistakes. Scripture detection only suggests a verse; an operator approves it by default. AI sermon notes can contain invented or misattributed content and must be checked by a person before you use them." }
            ],
            "children": []
          },
          {
            "inline": [
              {
                "kind": "strong",
                "children": [{ "kind": "text", "text": "Live events carry risk." }]
              },
              { "kind": "text", "text": " Rehearse, keep a backup plan, and do not rely on SelahCue as your only way to run a service. Licence changes never interrupt a presentation that is already running." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "Limits." }] },
              { "kind": "text", "text": " The software is provided \"as is\", and our liability is limited, except where the law does not allow this." }
            ],
            "children": []
          },
          {
            "inline": [
              { "kind": "strong", "children": [{ "kind": "text", "text": "Leaving." }] },
              { "kind": "text", "text": " You can stop using SelahCue at any time and contact us to request account closure. We can suspend or end access for serious misuse, with notice where we reasonably can." }
            ],
            "children": []
          }
        ]
      }
    ],
    "children": []
  },
  "parts": [
    {
      "label": "Part A",
      "title": "The agreement",
      "sections": [
        {
          "id": "s-1",
          "number": "1",
          "title": "About these Terms",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "These Terms of Service (\"" },
                { "kind": "strong", "children": [{ "kind": "text", "text": "Terms" }] },
                { "kind": "text", "text": "\") govern your use of:" }
              ],
              "clause": "1.1",
              "anchor": "s-1-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "the SelahCue desktop application, including its operator console and output window (the \"" },
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "Desktop Software" }]
                    },
                    { "kind": "text", "text": "\");" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "the SelahCue website at " },
                    { "kind": "code", "text": "https://selahcueapp.com" },
                    { "kind": "text", "text": ", including sign-up, sign-in and the customer portal;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "SelahCue accounts and platform services, including licences, device activation and downloads (the \"" },
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "Platform Services" }]
                    },
                    { "kind": "text", "text": "\"); and" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "the optional cloud features described in section " },
                    { "kind": "ref", "anchor": "s-12", "text": "12" },
                    { "kind": "text", "text": " (the \"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Cloud Features" }] },
                    { "kind": "text", "text": "\")," }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "together, the \"" },
                { "kind": "strong", "children": [{ "kind": "text", "text": "Services" }] },
                { "kind": "text", "text": "\"." }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "These Terms cover the desktop and website release. The separately documented SelahCue Controller has its own terms." }
              ],
              "clause": "1.2",
              "anchor": "s-1-2"
            },
            {
              "kind": "paragraph",
              "inline": [{ "kind": "text", "text": "These Terms include, by reference:" }],
              "clause": "1.3",
              "anchor": "s-1-3"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "our Privacy Policy at " },
                    { "kind": "code", "text": "https://selahcueapp.com/privacy" },
                    { "kind": "text", "text": "; and" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "the Free plan details on our pricing page (the \"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Plan Terms" }] },
                    { "kind": "text", "text": "\")." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Order of precedence." }]
                },
                { "kind": "text", "text": " If documents conflict, this order applies: a signed agreement between you and us; the Plan Terms; these Terms; then the Documentation." }
              ],
              "clause": "1.4",
              "anchor": "s-1-4"
            }
          ],
          "children": []
        },
        {
          "id": "s-2",
          "number": "2",
          "title": "Who agrees to these Terms",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "\"" },
                { "kind": "strong", "children": [{ "kind": "text", "text": "You" }] },
                { "kind": "text", "text": "\" and \"" },
                { "kind": "strong", "children": [{ "kind": "text", "text": "Customer" }] },
                { "kind": "text", "text": "\" mean the church or other organisation that uses the Services. The individual who creates an account, installs the Desktop Software or clicks to accept these Terms confirms that they:" }
              ],
              "clause": "2.1",
              "anchor": "s-2-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [{ "kind": "text", "text": "are at least 18 years old; and" }],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "have authority to accept these Terms for the organisation." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "If you use the Services only for yourself and not for an organisation, \"you\" means you personally. Some laws give individuals (consumers) rights that these Terms cannot remove; see section " },
                { "kind": "ref", "anchor": "s-18", "text": "18" },
                { "kind": "text", "text": "." }
              ],
              "clause": "2.2",
              "anchor": "s-2-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You accept these Terms by ticking the box when you create an account, or by installing or using the Desktop Software. If you do not agree, do not use the Services." }
              ],
              "clause": "2.3",
              "anchor": "s-2-3"
            }
          ],
          "children": []
        },
        {
          "id": "s-3",
          "number": "3",
          "title": "Definitions",
          "level": 3,
          "blocks": [
            { "kind": "paragraph", "inline": [{ "kind": "text", "text": "In these Terms:" }] },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Account" }] },
                    { "kind": "text", "text": "\" means your organisation's SelahCue account and its user logins." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Administrator" }] },
                    { "kind": "text", "text": "\" means a user your organisation has given the administrator role." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "AI Output" }] },
                    { "kind": "text", "text": "\" means any transcript, scripture suggestion, sermon-note draft or other output generated automatically by the Services." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "Customer Content" }]
                    },
                    { "kind": "text", "text": "\" means content you or your users create, import, display or process with the Services, including slides, songs, lyrics, media, service plans, themes, transcripts, corrections and sermon notes." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Device" }] },
                    { "kind": "text", "text": "\" means one installation of the Desktop Software on one computer." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Documentation" }] },
                    { "kind": "text", "text": "\" means the user guides and help pages we publish for the Services." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Plan" }] },
                    { "kind": "text", "text": "\" means the Free package of features, device allowance and usage allowances that applies to your Account." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Release" }] },
                    { "kind": "text", "text": "\" means a version of the Desktop Software that we make available to download." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Session" }] },
                    { "kind": "text", "text": "\" means one continuous run of a presentation in the Desktop Software, from start until it is closed." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "\"" },
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "Third-Party Components" }]
                    },
                    { "kind": "text", "text": "\" means software, content or services provided by someone other than us, including open-source software." }
                  ],
                  "children": []
                }
              ]
            }
          ],
          "children": []
        }
      ]
    },
    {
      "label": "Part B",
      "title": "Using SelahCue",
      "sections": [
        {
          "id": "s-4",
          "number": "4",
          "title": "Accounts",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Core presentation features of the Desktop Software work offline. You need an Account to activate and manage Devices and to use the Cloud Features. Free sign-up is self-service." }
              ],
              "clause": "4.1",
              "anchor": "s-4-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "One email address can belong to only one Account. Each organisation should have one Account." }
              ],
              "clause": "4.2",
              "anchor": "s-4-2"
            },
            {
              "kind": "paragraph",
              "inline": [{ "kind": "text", "text": "You must:" }],
              "clause": "4.3",
              "anchor": "s-4-3"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [{ "kind": "text", "text": "give accurate information and keep it up to date;" }],
                  "children": []
                },
                {
                  "inline": [{ "kind": "text", "text": "verify your email address;" }],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "keep passwords, enrolment keys and other credentials secret, and not share logins;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "make sure only people you authorise use your Account; and" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "tell us promptly at " },
                    { "kind": "code", "text": "support@selahcueapp.com" },
                    { "kind": "text", "text": " if you think your Account has been misused." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You are responsible for what your users do with your Account, and for choosing who has the Administrator role." }
              ],
              "clause": "4.4",
              "anchor": "s-4-4"
            }
          ],
          "children": []
        },
        {
          "id": "s-5",
          "number": "5",
          "title": "Your licence to the Desktop Software",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Subject to these Terms, we grant you a limited, non-exclusive, non-transferable, non-sublicensable licence, for the term of these Terms, to:" }
              ],
              "clause": "5.1",
              "anchor": "s-5-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "install the Desktop Software on computers that you own or control; and" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "use it for your organisation's own worship, ministry, events and productions," }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "within the device allowance and other limits of your Plan." }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Your users may operate the Desktop Software on your behalf. You are responsible for their use." }
              ],
              "clause": "5.2",
              "anchor": "s-5-2"
            },
            {
              "kind": "paragraph",
              "inline": [{ "kind": "text", "text": "You must not, and must not let anyone else:" }],
              "clause": "5.3",
              "anchor": "s-5-3"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "copy, modify or create derivative works of the Desktop Software, except as the law allows despite this restriction;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "reverse engineer, decompile or disassemble it, except as the law allows despite this restriction;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "remove, bypass or interfere with licensing, activation, signed licence files, watermarks or usage limits;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "sell, rent, lend, sublicense or otherwise make the Desktop Software available to anyone outside your organisation;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "remove or change any copyright, trademark or attribution notice; or" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "use the Services in breach of section " },
                    { "kind": "ref", "anchor": "s-11", "text": "11" },
                    { "kind": "text", "text": "." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Updates." }] },
                { "kind": "text", "text": " We release updates that fix problems, improve security or change features. Some updates are needed to keep using the Platform Services or Cloud Features." }
              ],
              "clause": "5.4",
              "anchor": "s-5-4"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Downloads and Releases." }]
                },
                { "kind": "text", "text": " When a Release is available for your platform, you can download it from our website without an Account or activated Device. We publish installers at fixed release paths. The website identifies the release currently offered for each supported platform. During the public beta the installers are not code-signed: Windows may show a SmartScreen warning and macOS a Gatekeeper warning before the Desktop Software first opens. Our website lists the SHA-256 checksum of each installer so you can check that the file you downloaded is the one we published. Download installers only from our website." }
              ],
              "clause": "5.5",
              "anchor": "s-5-5"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Third-Party Components." }]
                },
                { "kind": "text", "text": " The Desktop Software includes Third-Party Components, including open-source software. They are licensed under their own terms, which are listed in the Third-Party Notices included with SelahCue. Nothing in these Terms limits your rights under those licences." }
              ],
              "clause": "5.6",
              "anchor": "s-5-6"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We and our licensors keep all rights not expressly granted to you." }
              ],
              "clause": "5.7",
              "anchor": "s-5-7"
            }
          ],
          "children": []
        },
        {
          "id": "s-6",
          "number": "6",
          "title": "Devices, activation and offline use",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "To apply your Plan, each Device is activated once while online. Activation registers the Device against your Account and counts towards your Plan's device allowance." }
              ],
              "clause": "6.1",
              "anchor": "s-6-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "After activation, the Device keeps a signed licence file so it can run offline until the licence period ends, without connecting to us. When the Device is online, it refreshes its licence file automatically." }
              ],
              "clause": "6.2",
              "anchor": "s-6-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Administrators can see your organisation's Devices in the customer portal and remove a Device, including one that no longer works, to free its place in your allowance." }
              ],
              "clause": "6.3",
              "anchor": "s-6-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You may activate a Device using an Administrator sign-in or an enrolment key we issue to your organisation. Keep enrolment keys secret. Anyone who has the key can activate Devices on your Account." }
              ],
              "clause": "6.4",
              "anchor": "s-6-4"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Live services come first." }]
                },
                { "kind": "text", "text": " A change in your licence or Plan never interrupts a Session that is already running. Changes take effect when the next Session starts." }
              ],
              "clause": "6.5",
              "anchor": "s-6-5"
            }
          ],
          "children": []
        },
        {
          "id": "s-7",
          "number": "7",
          "title": "Free Plan and watermarking",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "The free Plan's features and limits are described on our pricing page." }
              ],
              "clause": "7.1",
              "anchor": "s-7-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Output from Devices on the free Plan shows a small SelahCue watermark. You must not remove or hide it. The Beta plan described in section " },
                { "kind": "ref", "anchor": "s-8", "text": "8" },
                { "kind": "text", "text": " has no watermark while it lasts." }
              ],
              "clause": "7.2",
              "anchor": "s-7-2"
            }
          ],
          "children": []
        }
      ]
    },
    {
      "label": "Part C",
      "title": "Free access, the public beta and allowances",
      "sections": [
        {
          "id": "s-8",
          "number": "8",
          "title": "Ongoing Free access and the public beta",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Free includes one activated Device, and 20 cloud transcription minutes and one sermon note per church per week. The allowances reset weekly. Section " },
                { "kind": "ref", "anchor": "s-12-4", "text": "12.4" },
                { "kind": "text", "text": " explains how use of the notes feature counts towards the weekly allowance." }
              ],
              "clause": "8.1",
              "anchor": "s-8-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Account sign-up, activation and public installer downloads have no payment step." }
              ],
              "clause": "8.2",
              "anchor": "s-8-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "The public beta." }] },
                { "kind": "text", "text": " While we run the public beta, an organisation that creates its own Account also receives the Beta plan, at no charge, on top of Free. The Beta plan starts when the organisation's Account is created, or the next time it activates a Device, if the Account was created before the beta started. It ends at the end of 5 May 2027 (00:00 UTC on 6 May 2027), whenever it started." }
              ],
              "clause": "8.3",
              "anchor": "s-8-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "What the Beta plan includes." }]
                },
                { "kind": "text", "text": " While it lasts, the Beta plan replaces the Free limits with:" }
              ],
              "clause": "8.4",
              "anchor": "s-8-4"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [{ "kind": "text", "text": "up to 10 activated Devices;" }],
                  "children": []
                },
                {
                  "inline": [{ "kind": "text", "text": "no watermark on output;" }],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "no plan limit on the number of screen outputs or NDI outputs; and" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "180 cloud transcription minutes (3 hours) and 5 sermon notes per church per week, counted as described in section " },
                    { "kind": "ref", "anchor": "s-12-4", "text": "12.4" },
                    { "kind": "text", "text": "." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Cloud Features during the beta." }]
                },
                { "kind": "text", "text": " The Cloud Features may not be available for all or part of the beta. We may switch them off on our servers, including at the start of the beta, and switch them on later, without changing these Terms. The allowances in sections " },
                { "kind": "ref", "anchor": "s-8-1", "text": "8.1" },
                { "kind": "text", "text": " and " },
                { "kind": "ref", "anchor": "s-8-4", "text": "8.4" },
                { "kind": "text", "text": " are the most you can use in a week while a Cloud Feature is available. They are not a promise that it is available. Unused allowance does not carry over to the next week and has no cash value." }
              ],
              "clause": "8.5",
              "anchor": "s-8-5"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "When the beta ends." }]
                },
                { "kind": "text", "text": " Your Account continues on Free, and the Free limits in sections " },
                { "kind": "ref", "anchor": "s-7", "text": "7" },
                { "kind": "text", "text": " and " },
                { "kind": "ref", "anchor": "s-8-1", "text": "8.1" },
                { "kind": "text", "text": " apply from that moment, even part-way through a week. Only the Device your organisation activated first, among its active Devices, stays connected. Your other Devices are not deactivated and keep the Customer Content stored on them, and core presentation features keep working offline, but they can no longer refresh their licence files or use the Cloud Features, and you cannot activate a new Device beyond the Free allowance. If an Administrator removes the first Device, the next Device in order of activation takes its place." }
              ],
              "clause": "8.6",
              "anchor": "s-8-6"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Changes to the beta." }]
                },
                { "kind": "text", "text": " We may extend the beta. We may end it early or reduce what the Beta plan includes only after giving account holders at least 30 days' notice, unless a change is needed sooner for security, to comply with the law or to stop misuse of the Services." }
              ],
              "clause": "8.7",
              "anchor": "s-8-7"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Beta software." }] },
                { "kind": "text", "text": " Releases and features offered during the beta are pre-release software. They can contain defects, change, or be removed, and they have not been tested on every combination of hardware, displays and networks. Rehearse with them before you rely on them in a live service and keep your own backups. Section " },
                { "kind": "ref", "anchor": "s-16-6", "text": "16.6" },
                { "kind": "text", "text": " explains the warranty position during the beta." }
              ],
              "clause": "8.8",
              "anchor": "s-8-8"
            }
          ],
          "children": []
        }
      ]
    },
    {
      "label": "Part D",
      "title": "Content, AI and acceptable use",
      "sections": [
        {
          "id": "s-9",
          "number": "9",
          "title": "Your content and Bible texts",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "You own your content." }]
                },
                { "kind": "text", "text": " As between you and us, you keep all rights in Customer Content. We claim no ownership of it." }
              ],
              "clause": "9.1",
              "anchor": "s-9-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "We do not receive local content." }]
                },
                { "kind": "text", "text": " The Desktop Software stores Customer Content on your Devices. We do not have access to it. If you send Customer Content to us, for example for support or through a Cloud Feature, you grant us a limited, non-exclusive licence to use it only to provide that support or feature to you, for as long as needed. We do not use it for any other purpose." }
              ],
              "clause": "9.2",
              "anchor": "s-9-2"
            },
            {
              "kind": "paragraph",
              "inline": [{ "kind": "strong", "children": [{ "kind": "text", "text": "Bible texts." }] }],
              "clause": "9.3",
              "anchor": "s-9-3"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "The Desktop Software includes these public-domain Bible translations: King James Version, World English Bible, American Standard Version, World English Bible British Edition and the Darby Translation." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "In the United Kingdom, printing of the King James Version is subject to rights held under Crown letters patent. If you are in the United Kingdom and intend to print or distribute King James Version text, check whether you need permission." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Your responsibilities for content." }]
                },
                { "kind": "text", "text": " You are responsible for:" }
              ],
              "clause": "9.4",
              "anchor": "s-9-4"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "having the rights and licences needed to display, stream, record or distribute Customer Content, including song lyrics, music, images, video, fonts and Bible translations (for example, through CCLI or publisher licences);" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "telling people when services may be recorded or transcribed, and getting any consent the law requires, including from parents or guardians where children may be heard;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "having the right to send audio and transcripts to the Cloud Features, if you turn them on;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "complying with data protection law for the personal data in Customer Content; and" }
                  ],
                  "children": []
                },
                {
                  "inline": [{ "kind": "text", "text": "keeping your own backups of Customer Content." }],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Feedback." }] },
                { "kind": "text", "text": " If you send us suggestions or feedback, we may use them without restriction or payment. This does not give us rights in your Customer Content." }
              ],
              "clause": "9.5",
              "anchor": "s-9-5"
            }
          ],
          "children": []
        },
        {
          "id": "s-10",
          "number": "10",
          "title": "AI features and their limits",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "SelahCue's live transcription, scripture detection and sermon-note features produce AI Output automatically. " },
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "AI Output can be wrong." }]
                },
                { "kind": "text", "text": " In particular:" }
              ],
              "clause": "10.1",
              "anchor": "s-10-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "transcripts can mishear words, names, accents and scripture references, especially with background noise, music or several speakers;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "scripture detection can suggest the wrong verse. By default, an operator must approve a suggestion before it is shown. If you turn on automatic display, you accept the higher risk of a wrong verse appearing on screen; and" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "AI sermon notes can leave out important points, misquote speakers, misattribute or invent content, and cite scripture incorrectly. The app labels notes as AI-generated and shows this warning." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You must have a person review AI Output before you display it, publish it or rely on it. You are responsible for what appears on your screens and in anything you publish." }
              ],
              "clause": "10.2",
              "anchor": "s-10-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "AI Output is not theological, pastoral, legal or other professional advice." }
              ],
              "clause": "10.3",
              "anchor": "s-10-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We do not promise that AI Output will be accurate, complete or suitable for any purpose." }
              ],
              "clause": "10.4",
              "anchor": "s-10-4"
            }
          ],
          "children": []
        },
        {
          "id": "s-11",
          "number": "11",
          "title": "Acceptable use",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [{ "kind": "text", "text": "You must not use the Services to:" }],
              "clause": "11.1",
              "anchor": "s-11-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "break any law or anyone's rights, including copyright, privacy and data protection rights;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "record, transcribe or broadcast people where you are not allowed to;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "display or distribute content that is unlawful, defamatory, hateful or that sexually exploits anyone;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "access a computer, network or Account without permission, or control a SelahCue Desktop that you are not authorised to operate;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "interfere with or disrupt the Services, or another organisation's use of them;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "probe, scan or test the security of our systems, except under a written agreement with us;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "send automated requests that place an unreasonable load on our servers, or get around rate limits;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "share Accounts, enrolment keys, access credentials or licence files outside your organisation; or" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "misuse Cloud Features, including by trying to get around usage allowances or using them for purposes unrelated to SelahCue." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You must run the Desktop Software only on networks and computers you are authorised to use, and keep device access under control." }
              ],
              "clause": "11.2",
              "anchor": "s-11-2"
            }
          ],
          "children": []
        },
        {
          "id": "s-12",
          "number": "12",
          "title": "Cloud Features",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "The Services can include two optional Cloud Features. They may be switched off on our servers for a time, as section " },
                { "kind": "ref", "anchor": "s-8-5", "text": "8.5" },
                { "kind": "text", "text": " explains:" }
              ],
              "clause": "12.1",
              "anchor": "s-12-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "Cloud transcription" }]
                    },
                    { "kind": "text", "text": " streams live audio from your Device directly to Deepgram. SelahCue does not receive the audio." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "AI sermon notes" }]
                    },
                    { "kind": "text", "text": " uses the transcript text selected for your request. Your Device sends it to SelahCue for temporary server processing with OpenAI. Your Device retrieves, validates and saves the draft before acknowledging receipt." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Each feature is off by default and requires Administrator opt-in. The Desktop Software explains who receives the data and that processing can happen in another country." }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Our Privacy Policy explains the separate data flows, temporary SelahCue storage and provider handling." }
              ],
              "clause": "12.2",
              "anchor": "s-12-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Cloud Features depend on third-party providers and internet access. They may be slower, limited or unavailable at times. If a Cloud Feature fails, your presentation is not affected." }
              ],
              "clause": "12.3",
              "anchor": "s-12-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Cloud Features use the allowances in section " },
                { "kind": "ref", "anchor": "s-8", "text": "8" },
                { "kind": "text", "text": ". When you use up an allowance, that feature is unavailable until the allowance resets. Presentation features continue." }
              ],
              "clause": "12.4",
              "anchor": "s-12-4"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "The service uses one note unit on successful publication of a draft for your Device to retrieve. A failed generation uses no note unit. Acknowledging a saved draft does not use another unit." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "If SelahCue's server confirms early loss of a published draft before its retrieval deadline and before acknowledgement, it provides one delivery credit for that note in the original allowance week. Normal expiry, acknowledgement and device reports alone do not qualify." }
                  ],
                  "children": []
                }
              ]
            }
          ],
          "children": []
        }
      ]
    },
    {
      "label": "Part E",
      "title": "Third parties, availability and support",
      "sections": [
        {
          "id": "s-13",
          "number": "13",
          "title": "Third-party services and components",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "The Services rely on Third-Party Components and services, including:" }
              ],
              "clause": "13.1",
              "anchor": "s-13-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "NDI" }] },
                    { "kind": "text", "text": " technology for network video output. NDI® is a registered trademark of Vizrt NDI AB." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Hugging Face" }] },
                    { "kind": "text", "text": ", from which the Desktop Software downloads speech-recognition model files when you first use live transcription." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Google Fonts" }] },
                    { "kind": "text", "text": ", which our website uses to load a font." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Deepgram" }] },
                    { "kind": "text", "text": " and " },
                    { "kind": "strong", "children": [{ "kind": "text", "text": "OpenAI" }] },
                    { "kind": "text", "text": ", which provide the Cloud Features." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    {
                      "kind": "strong",
                      "children": [{ "kind": "text", "text": "DigitalOcean Spaces" }]
                    },
                    { "kind": "text", "text": ", which stores and delivers our installers." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Sentry" }] },
                    { "kind": "text", "text": ", a service of Functional Software, Inc., which receives error reports from our servers and, only if you turn crash reports on in the Desktop Software's settings, crash reports from the Desktop Software, as our Privacy Policy explains. Crash reports are off unless you turn them on." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We are not responsible for third-party services we do not control, except where we engage them to provide the Services to you." }
              ],
              "clause": "13.2",
              "anchor": "s-13-2"
            }
          ],
          "children": []
        },
        {
          "id": "s-14",
          "number": "14",
          "title": "Availability, support and changes",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Core presentation features of the Desktop Software do not depend on our servers. Our website, Platform Services and Cloud Features are provided online and may sometimes be unavailable, for example during maintenance or outages. We try to keep interruptions short. If our Platform Services are unavailable, activated Devices keep running on their licence files." }
              ],
              "clause": "14.1",
              "anchor": "s-14-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "For support, email " },
                { "kind": "code", "text": "support@selahcueapp.com" },
                { "kind": "text", "text": "." }
              ],
              "clause": "14.2",
              "anchor": "s-14-2"
            },
            {
              "kind": "paragraph",
              "inline": [{ "kind": "text", "text": "We may change, add or remove features." }],
              "clause": "14.3",
              "anchor": "s-14-3"
            }
          ],
          "children": []
        }
      ]
    },
    {
      "label": "Part F",
      "title": "Ending, warranties and liability",
      "sections": [
        {
          "id": "s-15",
          "number": "15",
          "title": "Suspension and termination",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "By you." }] },
                { "kind": "text", "text": " You can stop using the Services at any time. An Administrator can email " },
                { "kind": "code", "text": "support@selahcueapp.com" },
                { "kind": "text", "text": " to request closure of your organisation's Account. For requests about your personal data, see the Privacy Policy." }
              ],
              "clause": "15.1",
              "anchor": "s-15-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "By us." }] },
                { "kind": "text", "text": " We may suspend or end your access to the Platform Services or Cloud Features, or end these Terms, if:" }
              ],
              "clause": "15.2",
              "anchor": "s-15-2"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "you seriously or repeatedly break these Terms and, if the problem can be fixed, do not fix it within 14 days of our notice;" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "we must do so to comply with the law or a court or regulator's order; or" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "your use creates a serious security risk, or risk of harm, to us, other customers or anyone else." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We give notice and an explanation where we reasonably can. In urgent cases we may act first and tell you as soon as possible." }
              ],
              "clause": "15.3",
              "anchor": "s-15-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "What happens when these Terms end." }]
                }
              ],
              "clause": "15.4",
              "anchor": "s-15-4"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "Your licence to the Desktop Software ends, and you must stop using it and uninstall it." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "Customer Content on your Devices stays with you. We do not delete it remotely." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "We handle your Account data as described in our Privacy Policy." }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "Sections " },
                    { "kind": "ref", "anchor": "s-9-1", "text": "9.1" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-9-5", "text": "9.5" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-10", "text": "10" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-16", "text": "16" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-17", "text": "17" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-18", "text": "18" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-19", "text": "19" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-20", "text": "20" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-21", "text": "21" },
                    { "kind": "text", "text": ", " },
                    { "kind": "ref", "anchor": "s-22", "text": "22" },
                    { "kind": "text", "text": " and " },
                    { "kind": "ref", "anchor": "s-24", "text": "24" },
                    { "kind": "text", "text": ", and any other terms that by their nature should continue, survive." }
                  ],
                  "children": []
                }
              ]
            }
          ],
          "children": []
        },
        {
          "id": "s-16",
          "number": "16",
          "title": "Warranties and disclaimers",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We provide the Services with reasonable care and skill." }
              ],
              "clause": "16.1",
              "anchor": "s-16-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Apart from that, and to the extent the law allows, the Services and AI Output are provided \"as is\" and \"as available\". We do not promise that the Services will be uninterrupted, error-free or compatible with all hardware, displays, audio equipment or networks." }
              ],
              "clause": "16.2",
              "anchor": "s-16-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Live production risk." }]
                },
                { "kind": "text", "text": " Live events depend on many things outside our control, including computers, displays, cables, networks, power and the people operating them. You are responsible for testing your setup before each event and for having a fallback." }
              ],
              "clause": "16.3",
              "anchor": "s-16-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You are responsible for the security and backups of your own computers and networks." }
              ],
              "clause": "16.4",
              "anchor": "s-16-4"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Nothing in this section removes rights you have under law that cannot be excluded. See section " },
                { "kind": "ref", "anchor": "s-18", "text": "18" },
                { "kind": "text", "text": "." }
              ],
              "clause": "16.5",
              "anchor": "s-16-5"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "No warranty during the beta." }]
                },
                { "kind": "text", "text": " The Beta plan and the Releases and features offered during the public beta are provided free of charge, \"as is\" and \"as available\". To the extent the law allows, section " },
                { "kind": "ref", "anchor": "s-16-1", "text": "16.1" },
                { "kind": "text", "text": " does not apply to them, and we give no warranty or promise about them, including about their availability, accuracy, quality or fitness for a particular purpose. Sections " },
                { "kind": "ref", "anchor": "s-16-5", "text": "16.5" },
                { "kind": "text", "text": ", " },
                { "kind": "ref", "anchor": "s-17-1", "text": "17.1" },
                { "kind": "text", "text": " and " },
                { "kind": "ref", "anchor": "s-18", "text": "18" },
                { "kind": "text", "text": " still apply." }
              ],
              "clause": "16.6",
              "anchor": "s-16-6"
            }
          ],
          "children": []
        },
        {
          "id": "s-17",
          "number": "17",
          "title": "Limitation of liability",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "What we do not limit." }]
                },
                { "kind": "text", "text": " Nothing in these Terms limits or excludes liability for death or personal injury caused by negligence, for fraud or fraudulent misrepresentation, or any other liability that the law does not allow to be limited or excluded." }
              ],
              "clause": "17.1",
              "anchor": "s-17-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Indirect losses." }] },
                { "kind": "text", "text": " Subject to section " },
                { "kind": "ref", "anchor": "s-17-1", "text": "17.1" },
                { "kind": "text", "text": ", neither party is liable for indirect or consequential loss, or for loss of profits, revenue, donations, goodwill or data, arising from these Terms or the Services." }
              ],
              "clause": "17.2",
              "anchor": "s-17-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Overall cap." }] },
                { "kind": "text", "text": " Subject to section " },
                { "kind": "ref", "anchor": "s-17-1", "text": "17.1" },
                { "kind": "text", "text": ", our total liability arising from these Terms or the Services in any 12-month period is limited to the greater of:" }
              ],
              "clause": "17.3",
              "anchor": "s-17-3"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "text", "text": "the fees you paid us for the Services in the 12 months before the event that caused the claim; and" }
                  ],
                  "children": []
                },
                { "inline": [{ "kind": "text", "text": "US$25,000." }], "children": [] }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Where you use only the free Plan, this cap still applies, subject to section " },
                { "kind": "ref", "anchor": "s-17-1", "text": "17.1" },
                { "kind": "text", "text": " and to consumer rights under section " },
                { "kind": "ref", "anchor": "s-18", "text": "18" },
                { "kind": "text", "text": "." }
              ],
              "clause": "17.4",
              "anchor": "s-17-4"
            }
          ],
          "children": []
        },
        {
          "id": "s-18",
          "number": "18",
          "title": "Consumer rights",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "If you are an individual using the Services for personal purposes, the consumer laws of the country where you live may give you rights that these Terms cannot exclude or limit. Nothing in these Terms affects those rights." }
              ],
              "clause": "18.1",
              "anchor": "s-18-1"
            }
          ],
          "children": []
        },
        {
          "id": "s-19",
          "number": "19",
          "title": "Indemnity",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "You agree to compensate us for reasonable losses and costs, including reasonable legal fees, arising from a third-party claim that:" }
              ],
              "clause": "19.1",
              "anchor": "s-19-1"
            },
            {
              "kind": "list",
              "items": [
                {
                  "inline": [{ "kind": "text", "text": "Customer Content infringes someone's rights; or" }],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "text", "text": "you recorded, transcribed or broadcast people in breach of the law." }
                  ],
                  "children": []
                }
              ]
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We will tell you promptly about such a claim, let you control its defence, and cooperate with you at your cost. We will not settle it without your consent, which you will not unreasonably withhold." }
              ],
              "clause": "19.2",
              "anchor": "s-19-2"
            }
          ],
          "children": []
        }
      ]
    },
    {
      "label": "Part G",
      "title": "General terms",
      "sections": [
        {
          "id": "s-20",
          "number": "20",
          "title": "Intellectual property",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We and our licensors own the Services, the Desktop Software, the Documentation and the SelahCue name and logos. These Terms do not give you any right to use our name or logos except to identify that you use SelahCue." }
              ],
              "clause": "20.1",
              "anchor": "s-20-1"
            }
          ],
          "children": []
        },
        {
          "id": "s-21",
          "number": "21",
          "title": "Privacy",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Our Privacy Policy explains how we handle personal data. Customer Content kept on your Devices stays under your organisation's control." }
              ],
              "clause": "21.1",
              "anchor": "s-21-1"
            }
          ],
          "children": []
        },
        {
          "id": "s-22",
          "number": "22",
          "title": "Governing law and disputes",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "These Terms are governed by the laws of the Federal Republic of Nigeria." }
              ],
              "clause": "22.1",
              "anchor": "s-22-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "If a dispute arises, each party will first try in good faith to resolve it by contacting the other in writing. If it is not resolved within 30 days, either party may refer it to the courts of Abeokuta, Ogun State, Nigeria." }
              ],
              "clause": "22.2",
              "anchor": "s-22-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "If you are a consumer, you may also have the right to bring a claim in the courts where you live. Nothing in this section removes that right." }
              ],
              "clause": "22.3",
              "anchor": "s-22-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "Either party may ask a court for urgent relief to protect its rights at any time." }
              ],
              "clause": "22.4",
              "anchor": "s-22-4"
            }
          ],
          "children": []
        },
        {
          "id": "s-23",
          "number": "23",
          "title": "Changes to these Terms",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "We may update these Terms. We post the new version at " },
                { "kind": "code", "text": "https://selahcueapp.com/terms" },
                { "kind": "text", "text": " and change the effective date." }
              ],
              "clause": "23.1",
              "anchor": "s-23-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "text", "text": "For material changes, we give account holders at least 7 days' notice by email or in the product, unless the change is required by law sooner or is needed for security. We ask Administrators to accept material changes before they continue to use the Platform Services, and we record that acceptance. If you do not agree, you can stop using the Services." }
              ],
              "clause": "23.2",
              "anchor": "s-23-2"
            }
          ],
          "children": []
        },
        {
          "id": "s-24",
          "number": "24",
          "title": "Other terms",
          "level": 3,
          "blocks": [
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Entire agreement." }] },
                { "kind": "text", "text": " These Terms, with the documents in section " },
                { "kind": "ref", "anchor": "s-1-3", "text": "1.3" },
                { "kind": "text", "text": ", are the whole agreement between you and us about the Services." }
              ],
              "clause": "24.1",
              "anchor": "s-24-1"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Assignment." }] },
                { "kind": "text", "text": " You may not transfer your rights under these Terms without our written consent. We may transfer our rights and obligations to a company that takes over our business or the Services, and we will tell you if we do." }
              ],
              "clause": "24.2",
              "anchor": "s-24-2"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Events outside our control." }]
                },
                { "kind": "text", "text": " Neither party is responsible for delay or failure caused by events outside its reasonable control." }
              ],
              "clause": "24.3",
              "anchor": "s-24-3"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Severability." }] },
                { "kind": "text", "text": " If a court finds any part of these Terms invalid, the rest stays in effect." }
              ],
              "clause": "24.4",
              "anchor": "s-24-4"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "No waiver." }] },
                { "kind": "text", "text": " If we do not enforce a right straight away, we can still enforce it later." }
              ],
              "clause": "24.5",
              "anchor": "s-24-5"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Notices." }] },
                { "kind": "text", "text": " We send notices to the email address of your Account's Administrators. You must send legal notices to " },
                { "kind": "code", "text": "support@selahcueapp.com" },
                { "kind": "text", "text": " or to 4, Law Castle, Taiwo Street, Omida, Abeokuta, Ogun State, Nigeria." }
              ],
              "clause": "24.6",
              "anchor": "s-24-6"
            },
            {
              "kind": "paragraph",
              "inline": [
                {
                  "kind": "strong",
                  "children": [{ "kind": "text", "text": "Compliance with law." }]
                },
                { "kind": "text", "text": " You must comply with the laws that apply to your use of the Services, including export control and sanctions laws." }
              ],
              "clause": "24.7",
              "anchor": "s-24-7"
            },
            {
              "kind": "paragraph",
              "inline": [
                { "kind": "strong", "children": [{ "kind": "text", "text": "Language." }] },
                { "kind": "text", "text": " These Terms are written in English. If we provide a translation and they differ, the English version applies, except where the law requires otherwise." }
              ],
              "clause": "24.8",
              "anchor": "s-24-8"
            }
          ],
          "children": []
        },
        {
          "id": "s-25",
          "number": "25",
          "title": "Contact",
          "level": 3,
          "blocks": [
            {
              "kind": "list",
              "items": [
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Email:" }] },
                    { "kind": "text", "text": " " },
                    { "kind": "code", "text": "support@selahcueapp.com" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Legal notices:" }] },
                    { "kind": "text", "text": " " },
                    { "kind": "code", "text": "support@selahcueapp.com" }
                  ],
                  "children": []
                },
                {
                  "inline": [
                    { "kind": "strong", "children": [{ "kind": "text", "text": "Post:" }] },
                    { "kind": "text", "text": " First Pavilion Technologies, 4, Law Castle, Taiwo Street, Omida, Abeokuta, Ogun State, Nigeria" }
                  ],
                  "children": []
                }
              ]
            }
          ],
          "children": []
        }
      ]
    }
  ]
}
