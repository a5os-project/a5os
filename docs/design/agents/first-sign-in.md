# First real sign-in

Everything so far ran against stand-in clients. These steps are the first test with a real
one. They need an A5OS candidate, a Claude subscription and about ten minutes.

1. **Install.** Open **Settings → AI**. Beside Claude Code choose **Install…**, then **Install**.
2. **Sign in for the sandbox.** Open the Claude Code row. Beside **Sandbox Sign-In** choose
   **Sign In**. A terminal prints an address. Open it in your browser, approve, and copy the code
   back if it asks for one. The terminal then shows a token and asks you to paste it. It stays
   hidden while you paste. Until this is done, **Answer With** does not list Claude Code.
3. **Choose it.** At the top of the page set **Answer With** to **Claude Code**.
4. **Ask.** Tap **Super**, type `? open display settings` and press **Enter**. A plan with one step
   should appear. Press **Down**, then **Enter**. Settings should open on Displays.
5. **Work in a sandbox.** In a terminal, inside any Git project you can spare, run
   `agent-start first-try --sandbox --client claude`. Ask it to add a line to a file and commit it.
   Leave with **Ctrl+B**, then **D**, and run `agent-sandbox export first-try`.

Your own Claude sign-in is not needed for any of this.

## What each step proves

| Step | Unproven until now |
| --- | --- |
| 1 | The verified install with Debian's npm 12 |
| 2 | Signing in through the proxy, and that the listed hosts are enough |
| 4 | Claude Code reports no tools, accepts the schema, and answers in the format that Lumen reads |
| 5 | A real client works in the sandbox, reaches its model and can commit |

## If a step fails

Note the exact words on screen. Never copy the token or the address into a report.

- **Step 2 or 5:** run `agent-sandbox show first-try`. It lists hosts that were blocked.
- **Step 4:** this prints the client's raw reply, which contains the request but no sign-in:

  ```sh
  echo '{"type":"object","additionalProperties":false,"required":["reply"],"properties":{"reply":{"type":"string"}}}' > /tmp/schema.json
  echo 'Say hello.' | agent-sandbox once claude --schema /tmp/schema.json
  ```

To undo everything, run `agent-sandbox remove first-try`, then choose **Remove…** below the other
Claude Code rows and leave **Also remove its sandbox sign-in** checked. This deletes the token from this
computer. To make it useless everywhere, follow **To revoke it** in the same dialog.
