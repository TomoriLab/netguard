import selectors
import socket

selector = selectors.DefaultSelector()
for port in (18080, 18081):
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("0.0.0.0", port))
    listener.listen()
    selector.register(listener, selectors.EVENT_READ)

while True:
    for key, _ in selector.select():
        connection, _ = key.fileobj.accept()
        with connection:
            connection.sendall(b"ready")
