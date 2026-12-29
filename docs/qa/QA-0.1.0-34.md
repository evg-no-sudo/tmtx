**English** · [Русский](QA-0.1.0-34.ru.md)

# TMTX 0.1.0-34

The Linux test run passed all 184 client tests and 3 installer tests. The Windows test binary was cross-compiled. The new UI cases ran on Linux.

- After a partial sync, the chat loads room members and shows their display names in the timeline and the read receipt and reaction list. Missing names fall back to Matrix IDs. A custom chat title takes precedence.
- In chats with 35 and 500 messages, a reaction to the last message kept the bottom in view. Adding a reaction while reading older messages left the scroll position unchanged.
- The attachment preview accepted the button or Enter. Shift+Enter left the preview open. A second Enter while sending did not queue a duplicate. The draft survived sending and cancellation.

See [Windows tests](../windows.md#verification) for the earlier Windows 10 and 11 virtual machine checks with Element Desktop, simulated devices and network interruptions. We did not repeat those calls on the final installer.
