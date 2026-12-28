package net.relay.client;

import android.content.Context;
import android.net.InetAddresses;
import android.net.ProxyInfo;
import android.net.VpnService;
import java.io.IOException;
import java.math.BigInteger;
import java.net.InetAddress;
import java.net.UnknownHostException;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class VpnNetwork {
  private final JSONObject settings;
  private final JSONObject addresses;
  private final List<String> exclusions;
  private final int port;

  private VpnNetwork(JSONObject response, int port) throws JSONException {
    settings = response.getJSONObject("settings");
    addresses = response.getJSONObject("vpnAddresses");
    exclusions = strings(response.getJSONArray("routeExcludes"));
    this.port = port;
  }

  static VpnNetwork load(Context context) throws IOException {
    try {
      JSONObject state = new JSONObject(Client.callNative(context,"{\"command\":\"state\",\"params\":{}}"));
      JSONObject settings = new JSONObject(Client.callNative(context,"{\"command\":\"network-read\",\"params\":{}}"));
      return new VpnNetwork(settings,state.getInt("port"));
    } catch (JSONException error) {
      throw new IOException("无法读取网络设置",error);
    }
  }

  int proxyPort() {return settings.optBoolean("vpnSystemProxy",false)?port:0;}

  private static List<String> strings(JSONArray array) throws JSONException {
    List<String> values = new ArrayList<>();
    for (int i=0;i<array.length();i++) values.add(array.getString(i));
    return values;
  }

  // Subtract prefixes rather than rely on excludeRoute(), which requires API 33.
  // The representation is network-address + prefix; canonicalization preserves
  // the full IPv4/IPv6 ranges even on pre-Android-13 devices.
  static final class Prefix {
    final BigInteger first;
    final int bits;
    final int length;
    Prefix(BigInteger first,int bits,int length) {
      this.bits=bits;
      this.length=length;
      this.first=first.shiftRight(bits-length).shiftLeft(bits-length);
    }
    static Prefix parse(String cidr) {
      String[] parts=cidr.split("/",2);
      byte[] bytes=InetAddresses.parseNumericAddress(parts[0]).getAddress();
      return new Prefix(new BigInteger(1,bytes),bytes.length*8,Integer.parseInt(parts[1]));
    }
    boolean covers(Prefix other) {
      return bits==other.bits&&length<=other.length&&first.equals(other.first.shiftRight(bits-length).shiftLeft(bits-length));
    }
    void subtract(Prefix minus,List<Prefix> output) {
      if (minus.covers(this)) return;
      if (!covers(minus)) {output.add(this);return;}
      int child=length+1;
      new Prefix(first,bits,child).subtract(minus,output);
      new Prefix(first.setBit(bits-child),bits,child).subtract(minus,output);
    }
    InetAddress address() throws UnknownHostException {
      byte[] bytes=new byte[bits/8];
      byte[] raw=first.toByteArray();
      int count=Math.min(bytes.length,raw.length);
      System.arraycopy(raw,raw.length-count,bytes,bytes.length-count,count);
      return InetAddress.getByAddress(bytes);
    }
  }

  private static void routes(VpnService.Builder vpn, List<String> include, List<String> exclude, boolean ipv6) throws IOException {
    for(int bits:new int[]{32,128}) {
      if(bits==128&&!ipv6) continue;
      List<Prefix> current=new ArrayList<>();
      for(String address:include) {
        Prefix prefix=Prefix.parse(address);
        if(prefix.bits==bits) current.add(prefix);
      }
      if(current.isEmpty()) current.add(new Prefix(BigInteger.ZERO,bits,0));
      for(String address:exclude) {
        Prefix prefix=Prefix.parse(address);
        if(prefix.bits!=bits) continue;
        List<Prefix> next=new ArrayList<>();
        for(Prefix route:current) route.subtract(prefix,next);
        current=next;
        if(current.size()>4096) throw new IOException("VPN 路由过多");
      }
      for(Prefix route:current) vpn.addRoute(route.address(),route.length);
    }
  }

  private static void address(VpnService.Builder vpn,String value) {
    String[] parts=value.split("/",2);
    vpn.addAddress(InetAddresses.parseNumericAddress(parts[0]),Integer.parseInt(parts[1]));
  }

  void apply(VpnService.Builder vpn) throws IOException {
    try {
      boolean ipv6=settings.getBoolean("ipv6");
      vpn.setMtu(settings.getInt("mtu"));
      address(vpn,addresses.getString("ipv4"));
      if(ipv6) address(vpn,addresses.getString("ipv6"));
      routes(vpn,strings(settings.getJSONArray("routeAddress")),exclusions,ipv6);
      String dns4=addresses.getString("dns4");
      vpn.addDnsServer(dns4).addRoute(dns4,32);
      if(ipv6) {
        String dns6=addresses.getString("dns6");
        vpn.addDnsServer(dns6).addRoute(dns6,128);
      }
      if(settings.getBoolean("allowBypass")) vpn.allowBypass();
      if(settings.getBoolean("vpnSystemProxy")) {
        // The Android API only accepts domain wildcard patterns, not WinINet-specific tokens.
        List<String> bypass=strings(settings.getJSONArray("bypassDomain"));
        bypass.removeIf(value->value.contains(":")||value.equals("<local>"));
        vpn.setHttpProxy(ProxyInfo.buildDirectProxy("127.0.0.1",port,bypass));
      }
    } catch(JSONException error) {
      throw new IOException("网络设置无效",error);
    }
  }
}
