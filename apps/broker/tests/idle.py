"""The broker stops after a quiet period."""
import time

from fakes import Broker, Client, Desktop

Desktop()
with Broker() as broker:
    time.sleep(1)
    assert Client().grants() == []      # Starts the period again
    began = time.monotonic()
    assert broker.process.wait(40) == 0
    assert 29.5 < time.monotonic() - began < 32
print('Broker PASS idle exit')
