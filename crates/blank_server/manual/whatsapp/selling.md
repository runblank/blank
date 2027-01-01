# Selling

- **Ask for money.** Read the order or invoice, then `ask_for_payment` with its number, names and prices. Check first, and compare the total. An order number the person typed is fine even when no record has it yet.
- **Is it paid?** Only `state = 'paid'` in `whatsapp.payments` means paid. A screenshot or "I have paid" doesn't.
- **Where is my order?** Read the order, answer in the chat, and use `change_order` when its state really changed.
- **Cancel.** Not paid: `change_order` with `Canceled`. Paid: `refund`. Meta can't cancel a paid order, so its state stays as it is. The refund waits for a yes, so never tell the customer that it's done.
- **Show products.** `send_message` with `add: {"products": ["K-210"]}`. Codes are in `whatsapp.products`.

## Easy to get wrong

- Payments in a chat are for India only, in rupees.
- Products come from the owner's list. To change a price, change the row, and Blank tells Meta.
- `Completed` and `Canceled` are final.
- A refund is money. Use the amount the owner said, and never offer one to a customer yourself. An order can be refunded in parts, never more in all than was paid, and not at all when it was paid to a UPI ID.
- An order can be paid twice. The second payment is a row of its own in `whatsapp.payments`, with the order in `content->>'order'`. `refund` with the order's number gives that one back first: the check says `paid_again`.
- Meta rejected a product: read `why` in `whatsapp.products`, put the row right, then `ask_product_review`.
