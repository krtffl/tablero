// tablero analytics — privacy-first, cookie-free tracking
// <script defer data-api="https://your-domain" src="https://your-domain/js/tablero.js"></script>
(function(){
  "use strict";
  var d=document,w=window,l=d.currentScript,
    api=l&&l.getAttribute("data-api")||"",
    exc=(l&&l.getAttribute("data-exclude")||"").split(",").map(function(s){return s.trim()});

  function ex(p){
    for(var i=0;i<exc.length;i++){
      var e=exc[i];if(!e)continue;
      if(e.endsWith("*")?p.startsWith(e.slice(0,-1)):p===e)return true;
    }return false;
  }

  function s(t,u,g,p){
    if(ex(new URL(u).pathname))return;
    var b={t:t,u:u,r:d.referrer||null,w:w.innerWidth};
    if(g)b.g=g;if(p)b.p=p;
    var j=JSON.stringify(b);
    if(navigator.sendBeacon)navigator.sendBeacon(api+"/api/event",j);
    else{var x=new XMLHttpRequest();x.open("POST",api+"/api/event",true);x.setRequestHeader("Content-Type","application/json");x.send(j);}
  }

  function pv(){s("pageview",w.location.href)}
  var last=w.location.pathname;
  function nav(){var c=w.location.pathname;if(c!==last){last=c;pv()}}

  w.addEventListener("popstate",nav);
  var _p=history.pushState;history.pushState=function(){_p.apply(this,arguments);nav()};
  var _r=history.replaceState;history.replaceState=function(){_r.apply(this,arguments);nav()};

  w.tablero={goal:function(n,p){s("goal",w.location.href,n,p)}};
  pv();
})();
