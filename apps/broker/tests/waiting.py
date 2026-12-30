"""The broker does not stop while a person has a question to answer."""
import time

from gi.repository import GLib

from fakes import Broker, Client, Desktop

desktop = Desktop()
desktop.answer = None
with Broker() as broker:
    call = Client().start('files.search', {'query': 'invoice'})
    _, reply = desktop.wait_for_prompt()
    time.sleep(32)
    assert broker.process.poll() is None and call.done.empty()
    reply.return_value(GLib.Variant('(s)', ('allowed',)))
    call.result()
print('Broker PASS waits for a person')
