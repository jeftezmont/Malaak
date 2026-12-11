# Malaak · Interfaz de terminal

- La vista inicial es **Todos los chats**. `Tab` alterna con **Pendientes**. Cada fila muestra el chat, la señal de pendiente (`@` o `●`) y una línea del mensaje. La selección tiene también un cursor visible.
- Una sola vista en terminales estrechas; desde 96 columnas, lista de 34 columnas a la izquierda y conversación a la derecha. Antes de abrir un chat se ve una vista previa. `Enter` abre el chat y enfoca el editor. La conversación sigue abierta mientras se recorre la lista o se busca otro chat.
- El historial distingue el autor, la fecha y el mensaje. Los mensajes propios tienen fondo y un borde de acento a la izquierda. El historial sigue los mensajes nuevos al estar al final y conserva la posición al cargar mensajes anteriores. El título indica la carga y la primera fila marca el inicio de la conversación.
- Las fotos se muestran dentro del historial. La foto del borrador tiene una miniatura más pequeña, con nombre y dimensiones sobre el editor. `Ctrl+X` la quita sin borrar el comentario.
- El editor permanece al pie de la conversación, crece hacia arriba hasta seis líneas y conserva el foco después de enviar. **Mensaje** indica el chat y **Responder a** muestra el autor del mensaje elegido. Los atajos de la última línea cambian con el foco.
- Se usa la tipografía de la terminal y se respeta su tema claro u oscuro. En oscuro, el acento es `#85D8EC`, la selección `#204355` y el texto secundario `#A4B4C1`.
- El QR siempre es negro sobre blanco con cuatro módulos de margen. Si no cabe entero se muestra el tamaño necesario; nunca se recorta. La pantalla de contraseña no conserva el QR.
