// Everything a non-developer may want to change on the landing.
window.JARVIS = {
  // Price of Jarvis Cloud for a month in Telegram Stars: CLOUD_STARS in bot/wrangler.jsonc.
  stars: 400,
  // The same in USD, shown when Paddle below is set up.
  price: { monthly: 7, yearly: 59 },
  // Paddle Billing (paddle.com). Until `token` and the price IDs are set the
  // button opens the bot, where the cloud is paid for in Stars.
  // token: a client-side token (Developer tools → Authentication), "live_…" or "test_…".
  paddle: {
    token: "",
    prices: { monthly: "", yearly: "" },
  },
};
