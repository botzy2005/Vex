# VEX redesign, stage 7: AI Assistant

## Header

* **Provider picker**: the provider/model chip now opens a menu listing every provider with the model chosen for it
  ("no model" where none is set). Choosing one switches the assistant in place (each provider keeps its own model, as
  before); "Keys and models…" opens Settings. The chip is locked while an answer is streaming, and the menu closes on
  Escape without collapsing the island.

## Conversation

* Your messages use a neutral bubble (the accent is kept for actions: send, the streaming caret, links).
* Every answer has a **copy button** next to its time (shown on hover or keyboard focus) that copies the reply's
  Markdown text. Code blocks keep their own Copy button.
* **One error at a time**: when a request fails, the error card (with Open Settings / Dismiss) replaces the empty
  state's setup hint and the face's error line instead of repeating them. Dismissing it brings the hint back.
* Streaming is unchanged in behaviour: typing dots with honest elapsed time until text arrives, then a caret at the end
  of the growing text.

## Composer

* The input is now a text box that grows with its text up to four lines and then scrolls. **Enter sends**, Shift+Enter
  adds a line; Enter during IME composition does not send.
* The disabled microphone button ("voice input arrives in a later milestone") is removed: VEX has no voice assistant
  and none is planned.
* The music-sharing row (Share song, Share lyrics and the privacy note) appears only while music is playing; with no
  music there is nothing to share, so the row no longer takes a line.

## Not changed

* Providers, keys, model lists, request handling, context rules (music is shared only when asked or a chip is pressed)
  and chat history storage are unchanged. No voice or wake word.

## Tests

* New `tests/assistant_chat_ui_test.py` (11 checks): no voice button and a multi-line composer, growth limit and
  Shift+Enter, Enter sends and clears, copy button copies the reply, the picker switches provider in place, stays inside
  the island with nothing covering its items, Escape does not collapse the island, and links to Settings, the picker
  is locked while streaming, one error at a time, the music row only with music, long answers and code stay inside the
  island, Daylight colours, no page errors.
* `tests/ui_test.py` "unconfigured assistant refuses honestly…" now also asserts the single-error rule (the setup hint
  is hidden while the error card is shown and returns after Dismiss); everything it checked before is still checked.
