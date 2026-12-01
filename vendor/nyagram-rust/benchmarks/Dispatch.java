import com.fasterxml.jackson.databind.ObjectMapper;
import pro.kaleert.nyagram.api.objects.Update;
import pro.kaleert.nyagram.command.*;
import pro.kaleert.nyagram.core.*;
import pro.kaleert.nyagram.core.registry.CommandRegistry;
import pro.kaleert.nyagram.core.concurrency.NyagramExecutor;
import pro.kaleert.nyagram.core.spi.NyagramBotConfig;
import pro.kaleert.nyagram.dispatcher.CommandDispatcherImpl;
import pro.kaleert.nyagram.middleware.MiddlewareDispatcher;
import java.util.*;
import java.util.concurrent.atomic.AtomicLong;

@BotCommand
public class Dispatch {
 static final AtomicLong count=new AtomicLong();
 static final String PAYLOAD="{\"update_id\":1,\"message\":{\"message_id\":1,\"date\":1,\"from\":{\"id\":7,\"is_bot\":false,\"first_name\":\"User\"},\"chat\":{\"id\":7,\"type\":\"private\"},\"text\":\"/bench\"}}";
 @CommandHandler("/bench") public CommandResult bench(){count.incrementAndGet();return CommandResult.noResponse();}
 public static void main(String[] args)throws Exception{
  int iterations=Integer.parseInt(args[0]);
  var config=new NyagramBotConfig(){public String getBotToken(){return "1:test";}public String getBotUsername(){return "test";}public int getWorkerThreadCount(){return 2;}};
  var executor=new NyagramExecutor(config);
  try{
   var registry=new CommandRegistry();registry.postProcessAfterInitialization(new Dispatch(),"bench");
   var middleware=new MiddlewareDispatcher(List.of());middleware.init();
   var dispatcher=new CommandDispatcherImpl(registry,List.of(),List.of(),List.of(),middleware,executor,null,event->{},null,null,Optional.empty(),Optional.empty());dispatcher.init();
   var mapper=new ObjectMapper();long start=System.nanoTime();
   for(int i=0;i<iterations;i++)dispatcher.dispatch(mapper.readValue(PAYLOAD,Update.class)).join();
   if(count.get()!=iterations)throw new AssertionError("processed="+count.get());
   System.out.printf("processed=%d seconds=%.6f%n",iterations,(System.nanoTime()-start)/1e9);
  }finally{executor.shutdown();}
 }
}
