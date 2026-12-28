package net.relay.client;

import java.math.BigInteger;
import java.util.ArrayList;
import java.util.List;

public final class VpnNetworkPrefixTest {
  public static void main(String[] args) throws Exception {
    for(int bits:new int[]{32,128}) {
      VpnNetwork.Prefix all=new VpnNetwork.Prefix(BigInteger.ZERO,bits,0);
      VpnNetwork.Prefix excluded=new VpnNetwork.Prefix(BigInteger.ONE.shiftLeft(bits-1),bits,8);
      List<VpnNetwork.Prefix> routes=new ArrayList<>();
      all.subtract(excluded,routes);
      BigInteger sum=BigInteger.ZERO;
      for(VpnNetwork.Prefix route:routes) {
        if(route.covers(excluded)||excluded.covers(route))throw new AssertionError("overlapping route");
        sum=sum.add(BigInteger.ONE.shiftLeft(bits-route.length));
      }
      if(!sum.equals(BigInteger.ONE.shiftLeft(bits).subtract(BigInteger.ONE.shiftLeft(bits-8))))throw new AssertionError("address count changed");
    }
    System.out.println("IPv4/IPv6 route subtraction passed");
  }
}
