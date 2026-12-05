// Waits until the app answers, then opens its pages. Each try has its own address: AXIS OS blocks
// a client that asks for the same address about five times in 30 seconds.
(function () {
  var tries = 0;
  function failed() {
    document.getElementById('box').className = 'failed';
    document.getElementById('title').textContent = 'The app does not answer';
    document.getElementById('text').innerHTML = 'Check on the Apps page that it is running, then <a href="redirect.html">try again</a>.';
  }
  function look() {
    tries += 1;
    fetch('api/view/info?n=' + Date.now().toString(36), { cache: 'no-store' }).then(function (res) {
      if (res.ok) location.replace('ui/');
      else if (tries < 20) setTimeout(look, 1500);
      else failed();
    }, function () {
      if (tries < 20) setTimeout(look, 1500);
      else failed();
    });
  }
  look();
})();
