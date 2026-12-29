**English** · [Русский](QA-0.1.0-36.ru.md)

# TMTX 0.1.0-36

All 191 client tests and 3 installer tests passed on Linux.

- At window widths of 720 and 1200 pixels, pasting 18 lines expanded the message field upward. The attachment and emoji controls stayed in place. Clicking Send queued one message and restored the field to its original height.
- The paperclip opened the attachment menu above the draft. Opening and dismissing the menu left the clipboard untouched and preserved the draft. The emoji picker opened from the smiley.
- We reviewed the floating composer in the light and dark themes with a test conversation, including a 720 × 480 window.
- The Windows x64 client and test binary were cross-compiled. We did not repeat the [Windows virtual machine tests](../windows.md#verification) for this release.
