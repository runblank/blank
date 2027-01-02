# WhatsApp on records

WhatsApp's chats are a place of their own. What you do here is put them together with the
business's records, wherever that helps: the chat on a record, a record beside the chat, and a
button that opens a chat or a template. Nothing of this is there until you place it. None of
it sends anything: the person writes and presses Send.

## A phone number on a record

Everything here finds people by their phone number. Keep it in a text column, show it as a
column of the list, and give it `"as": "phone"` in the list's `"edit"` (the guide on
`editing`). One number in one cell. It can be written the way people write it: a number
without a country is one of the country of the business's own number.

## The chat on a record

```json
{"title": "Roof repair",
 "whatsapp": ["+91 98450 11223"]}
```

`"whatsapp"` in what a sheet returns lists the phone numbers whose chats the record shows:
its own, or those of a record it belongs to, looked up in the sheet's function. The person
reads the chat there and writes in it. Somebody who wrote to two of the business's numbers
has two chats, one below the other, the newest first. A person who may not see a chat does not
see it there either. Leave empty numbers out of the list: without one there is nothing.

In a `"layout"` its part is `{"part": "whatsapp"}`, 420 pixels high unless you give a
`"height"`. It needs about 400 pixels of width, so give it a row of its own or the larger share.

## A record beside the chat

In the comment of a list, inside `{"list": {...}}`:

```json
"whatsapp": {"beside": ["Stage", "Starts", "Price"]}
```

Whoever opens a chat then sees the rows of this list with the same phone number at the right
of it: the name of each row, which opens its sheet when the list links it, and these columns
under their names. Name the two to six columns that help somebody answer. It works only for a
list whose phone column has `"as": "phone"`. Several lists may say it: they stand by their
`"order"`, lowest first.

## A button

An action with `"whatsapp"` in place of `"act"` opens the chat with somebody:

```json
"actions": [{"label": "Open chat",
             "whatsapp": {"to": "+91 98450 11223"}}]
```

With a template it opens that template instead, filled in and ready to be sent:

```json
"actions": [{"label": "Remind them",
             "whatsapp": {"to": "+91 98450 11223",
                          "template": "visit_reminder", "language": "English",
                          "values": {"1": "Ann", "2": "January 5"}}}]
```

- `"to"`: their phone number. Leave the button out when the record has none.
- `"template"` and `"language"`: both, as they stand in `whatsapp.templates`. Use one that is
  active. Without them the button opens the chat.
- `"values"`: what stands in the field of each variable at first, looked up in the sheet's
  function. The names are those in the template's `variables`. The person sees them in the
  message and can change them before they press Send. A variable you leave out has an empty
  field.

The rows of a list get the same button in their menu from the list's comment. The phone number
is the one in the row, and a row without one has no button. Each variable takes a column of the
list, by the name above it, or the same text for every row:

```json
"whatsapp": {"button": {"label": "Remind them",
                        "template": "visit_reminder", "language": "English",
                        "values": {"1": {"column": "Name"}, "2": {"text": "10 am"}}}}
```

`"beside"` and `"button"` stand together in one `"whatsapp"`.
